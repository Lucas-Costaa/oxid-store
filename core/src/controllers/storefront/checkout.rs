use axum::{
    extract::{Path, Query},
    http::HeaderMap,
};
use loco_rs::prelude::*;
use uuid::Uuid;

use crate::{
    plugins::manager::{self as plugin_manager, ShippingRatesInput},
    services::{
        audit::{self, AuditActor},
        auth::{AuthUser, OptionalAuthUser},
        checkout::{
            self, CheckoutInput, ListOrdersFilter, OrderDetail, PaginatedStorefrontOrders,
            StorefrontOrderDetail,
        },
        downloads, installments,
        order_messages::{self, NewMessageInput},
        rate_limit::{self, Peer},
    },
};

pub(crate) async fn create_order(
    OptionalAuthUser(user): OptionalAuthUser,
    State(ctx): State<AppContext>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Json(mut input): Json<CheckoutInput>,
) -> Result<Response> {
    if input.customer_email.is_none() {
        input.customer_email = user.as_ref().map(|u| u.email.clone());
    }
    let ip = audit::extract_ip(&headers);
    input.remote_ip = rate_limit::customer_ip(peer, &headers);
    let actor = match &user {
        Some(u) => AuditActor::customer(u, ip),
        None => AuditActor::guest_customer(input.customer_email.as_deref(), ip),
    };
    let customer_id = user.map(|u| u.id);
    let order = checkout::checkout_from_cart(&ctx, input, customer_id, &actor).await?;
    format::json(checkout::storefront_detail(&ctx.db, order).await?)
}

pub(crate) async fn list_my_orders(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Query(filter): Query<ListOrdersFilter>,
) -> Result<Response> {
    // Bought without signing in after the e-mail was proven: it shows up here.
    crate::services::social_login::link_guest_orders(&ctx.db, auth.user.id).await?;
    let orders = checkout::list_orders(&ctx, Some(auth.user.id), filter).await?;
    format::json(PaginatedStorefrontOrders::from(orders))
}

pub(crate) async fn get_my_order(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    crate::services::social_login::link_guest_orders(&ctx.db, auth.user.id).await?;
    let order = checkout::get_order_by_id(&ctx, id).await?;
    if order.customer_id != Some(auth.user.id) && !auth.user.is_admin_panel_user() {
        return Err(Error::Unauthorized("cannot access this order".to_string()));
    }
    format::json(checkout::storefront_detail(&ctx.db, order).await?)
}

/// Pedido do próprio cliente. `404` para os demais, sem revelar que existem.
async fn own_order(ctx: &AppContext, auth: &AuthUser, id: Uuid) -> Result<OrderDetail> {
    let order = checkout::get_order_by_id(ctx, id).await?;
    if order.customer_id != Some(auth.user.id) {
        return Err(Error::NotFound);
    }
    Ok(order)
}

pub(crate) async fn pay_my_order(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Peer(peer): Peer,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response> {
    own_order(&ctx, &auth, id).await?;
    // The body is optional: most payments have none.
    let input = if body.is_empty() {
        checkout::PayOrderInput::default()
    } else {
        serde_json::from_slice::<checkout::PayOrderInput>(&body)
            .map_err(|_| Error::BadRequest("invalid request body".to_string()))?
    };
    let ip = rate_limit::customer_ip(peer, &headers);
    let order = checkout::resume_payment(&ctx, id, auth.user.email, input, ip).await?;
    format::json(checkout::storefront_detail(&ctx.db, order).await?)
}

pub(crate) async fn cancel_my_order(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    own_order(&ctx, &auth, id).await?;
    let order = checkout::cancel_my_order(&ctx, id, &auth.audit_actor()).await?;
    format::json(checkout::storefront_detail(&ctx.db, order).await?)
}

/// The customer says the order arrived: a shipped order becomes delivered.
pub(crate) async fn confirm_my_receipt(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    own_order(&ctx, &auth, id).await?;
    let order = checkout::confirm_receipt(&ctx, id, &auth.audit_actor()).await?;
    format::json(checkout::storefront_detail(&ctx.db, order).await?)
}

pub(crate) async fn list_my_messages(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    own_order(&ctx, &auth, id).await?;
    format::json(order_messages::read_thread(&ctx, id, false).await?)
}

pub(crate) async fn post_my_message(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<NewMessageInput>,
) -> Result<Response> {
    own_order(&ctx, &auth, id).await?;
    format::json(order_messages::post_message(&ctx, id, false, input).await?)
}

pub(crate) async fn calculate_shipping(
    State(ctx): State<AppContext>,
    Json(input): Json<ShippingRatesInput>,
) -> Result<Response> {
    let quotes = plugin_manager::calculate_shipping_rates(&ctx, input).await?;
    format::json(quotes)
}

pub(crate) async fn lookup_address(
    State(ctx): State<AppContext>,
    Path(zip): Path<String>,
) -> Result<Response> {
    let address = plugin_manager::lookup_address(&ctx, &zip).await?;
    format::json(address)
}

pub(crate) async fn list_payment_methods(State(ctx): State<AppContext>) -> Result<Response> {
    let methods = plugin_manager::list_active_payment_methods(&ctx).await?;
    format::json(methods)
}

/// Query of `GET /storefront/installments`.
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct InstallmentQuoteQuery {
    /// The amount to pay, in cents. Only for showing the options: the checkout works them out again
    /// from the real order.
    pub total_cents: i64,
}

/// Card installment options for an amount (the order total before any fee).
pub(crate) async fn quote_installments(
    State(ctx): State<AppContext>,
    Query(q): Query<InstallmentQuoteQuery>,
) -> Result<Response> {
    format::json(installments::quote(&ctx, q.total_cents).await?)
}

/// Card installment options for the customer's own order that is still awaiting payment.
pub(crate) async fn order_installments(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    let order = own_order(&ctx, &auth, id).await?;
    format::json(installments::quote(&ctx, order.total_cents - order.installment_fee_cents).await?)
}

#[derive(serde::Deserialize)]
pub(crate) struct DownloadQuery {
    exp: i64,
    sig: String,
}

/// Downloads of the customer's own order, each with a fresh signed link.
pub(crate) async fn list_my_downloads(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    own_order(&ctx, &auth, id).await?;
    format::json(downloads::list_for_order(&ctx, id).await?)
}

/// Serves a file to whoever holds a valid signed link. The link is the credential, so it also
/// works for guest orders and from the e-mail.
pub(crate) async fn download_file(
    State(ctx): State<AppContext>,
    Path(grant_id): Path<Uuid>,
    Query(q): Query<DownloadQuery>,
) -> Result<Response> {
    let opened = downloads::open(&ctx, grant_id, q.exp, &q.sig).await?;
    let file = tokio::fs::File::open(&opened.path)
        .await
        .map_err(|_| Error::NotFound)?;
    let body = axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file));
    let name = opened.file_name.replace('"', "");
    let ascii: String = name.chars().map(|c| if c.is_ascii() { c } else { '_' }).collect();
    let encoded: String = name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    Ok(axum::response::Response::builder()
        .header("content-type", "application/octet-stream")
        .header("content-length", opened.size_bytes.to_string())
        .header(
            "content-disposition",
            format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}"),
        )
        .header("x-content-type-options", "nosniff")
        .header("cache-control", "private, no-store")
        .body(body)
        .map_err(|e| Error::string(&e.to_string()))?)
}
