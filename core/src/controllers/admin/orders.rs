use axum::extract::{Path, Query};
use loco_rs::prelude::*;
use uuid::Uuid;

use crate::services::{
    auth::AuthAdmin,
    checkout::{self, ListOrdersFilter, UpdateOrderInput, UpdateOrderStatusInput},
    invoices::{self, InvoiceInput},
    order_messages::{self, ListConversationsFilter, NewMessageInput, ResolveInput},
};

pub(crate) async fn list(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Query(filter): Query<ListOrdersFilter>,
) -> Result<Response> {
    let orders = checkout::list_orders(&ctx, None, filter).await?;
    format::json(orders)
}

pub(crate) async fn counts(_admin: AuthAdmin, State(ctx): State<AppContext>) -> Result<Response> {
    let counts = checkout::order_status_counts(&ctx).await?;
    format::json(counts)
}

pub(crate) async fn get_one(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    let order = checkout::get_order_by_id(&ctx, id).await?;
    format::json(order)
}

pub(crate) async fn update_status(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<UpdateOrderStatusInput>,
) -> Result<Response> {
    let order =
        checkout::update_order_status(&ctx, id, input.status, input.refund.unwrap_or(true), &admin.audit_actor())
            .await?;
    format::json(order)
}

pub(crate) async fn update(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<UpdateOrderInput>,
) -> Result<Response> {
    let order = checkout::update_order(&ctx, id, input, &admin.audit_actor()).await?;
    format::json(order)
}

pub(crate) async fn record_invoice(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<InvoiceInput>,
) -> Result<Response> {
    format::json(invoices::record(&ctx, id, input, &admin.audit_actor()).await?)
}

pub(crate) async fn list_messages(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    format::json(order_messages::read_thread(&ctx, id, true).await?)
}

pub(crate) async fn post_message(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<NewMessageInput>,
) -> Result<Response> {
    format::json(order_messages::post_message(&ctx, id, true, input).await?)
}

pub(crate) async fn list_conversations(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Query(filter): Query<ListConversationsFilter>,
) -> Result<Response> {
    format::json(order_messages::list_conversations(&ctx, filter).await?)
}

pub(crate) async fn resolve_messages(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<ResolveInput>,
) -> Result<Response> {
    order_messages::resolve(&ctx, id, input).await?;
    format::empty()
}

pub(crate) async fn sales_report(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Query(query): Query<crate::services::reports::ReportQuery>,
) -> Result<Response> {
    format::json(crate::services::reports::sales(&ctx, query).await?)
}

pub(crate) async fn store_health(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    format::json(crate::services::reports::health(&ctx).await?)
}

pub(crate) async fn dismiss_alert(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Json(input): Json<crate::services::reports::DismissInput>,
) -> Result<Response> {
    crate::services::reports::dismiss(&ctx, input).await?;
    format::empty_json()
}

pub(crate) async fn dashboard(_admin: AuthAdmin, State(ctx): State<AppContext>) -> Result<Response> {
    let stats = checkout::get_dashboard_stats(&ctx).await?;
    format::json(stats)
}

pub(crate) async fn list_downloads(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    format::json(crate::services::downloads::list_for_order(&ctx, id).await?)
}

pub(crate) async fn reset_download(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, grant_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    crate::services::downloads::reset(&ctx, id, grant_id, &admin.audit_actor()).await?;
    format::empty()
}

pub(crate) async fn revoke_download(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, grant_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    crate::services::downloads::set_revoked(&ctx, id, grant_id, true, &admin.audit_actor()).await?;
    format::empty()
}

pub(crate) async fn restore_download(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, grant_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    crate::services::downloads::set_revoked(&ctx, id, grant_id, false, &admin.audit_actor()).await?;
    format::empty()
}

pub(crate) async fn resend_downloads(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    crate::services::downloads::resend(&ctx, id, &admin.audit_actor()).await?;
    format::empty()
}
