use std::collections::{HashMap, HashSet};

use chrono::{Duration, Utc};
use loco_rs::prelude::*;
use sea_orm::{
    sea_query::{Expr, Func},
    ColumnTrait, Condition, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::services::{catalog::AFFILIATE_PRODUCT_TYPE, marketing};
use crate::{
    models::{
        cart_items, carts, discounts as discounts_model, order_items, order_messages, orders,
        product_images, product_variants, products, users,
    },
    plugins::{
        self,
        manager::PluginShippingQuote,
        traits::{CardData, GatewayCard, CardToken, OrderPaymentContext, PayerAddress, ShippingItem},
    },
    services::{
        audit::{self, AuditActor, StockChangeEntry},
        after_sales, catalog, discounts,
        email_texts::Language,
        events::{self, DomainEventInput},
        installments, invoices,
        store_settings,
        subscriptions,
    },
};

const RESERVATION_TTL_MINUTES: i64 = 30;

fn affiliate_cart_error(locale: &str) -> Error {
    Error::BadRequest(Language::from_locale(locale).pick(
        "Remova os produtos afiliados do carrinho para finalizar a compra.",
        "Quita los productos afiliados del carrito para finalizar la compra.",
        "Remove affiliate products from your cart before checking out.",
    ).to_string())
}
/// `returned` is set by the core when the last unit of the order is back in the store; the admin
/// can filter by it but cannot choose it.
const FILTER_STATUSES: [&str; 7] = [
    "pending_payment",
    "paid",
    "processing",
    "shipped",
    "delivered",
    "returned",
    "canceled",
];
const ALLOWED_ADMIN_STATUSES: [&str; 6] = [
    "pending_payment",
    "paid",
    "processing",
    "shipped",
    "delivered",
    "canceled",
];

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CheckoutInput {
    pub cart_id: Uuid,
    pub shipping_address: Value,
    /// Shipping service chosen by the customer; the price is recalculated on the server.
    pub shipping_service_code: Option<String>,
    /// Optional: shipping plugin slug, to tell apart equal codes from different plugins.
    pub shipping_plugin_slug: Option<String>,
    pub coupon_code: Option<String>,
    pub payment_plugin_id: Option<String>,
    pub customer_email: Option<String>,
    /// Who pays. Needed only by gateways that ask for it (see `requires_document` of the plugin);
    /// the name falls back to the recipient of the shipping address.
    pub customer_name: Option<String>,
    /// CPF or CNPJ, with or without the mask. Checked by its digits.
    pub customer_document: Option<String>,
    /// `pix`, `boleto` or `credit_card`, for plugins that offer several (`payment_methods`).
    pub payment_method: Option<String>,
    /// The card typed in the checkout, only for a plugin that shows its own card form. Handed to
    /// the plugin and dropped: it is never stored or logged.
    pub card: Option<CardData>,
    /// For a plugin whose card fields come from the gateway (`card_token_form`): its one-time token.
    pub gateway_card: Option<GatewayCard>,
    /// Card payments only: how many installments. Only the number: the server works out the fee and
    /// the values, and refuses a number that is not one of the options (`GET /storefront/installments`).
    /// Ignored for other payment methods.
    pub installments: Option<u8>,
    /// The buyer ticked "I want to receive offers". `false` changes nothing: a checkout never
    /// withdraws. For a guest it takes effect once the e-mail is proven.
    #[serde(default)]
    pub marketing_opt_in: bool,
    /// The customer's address, set by the controller from the request; the client cannot send it.
    #[serde(skip)]
    #[schemars(skip)]
    pub remote_ip: Option<String>,
}

/// Body of `POST /orders/{id}/pay`, optional: the card, only for a plugin that shows its own card form.
#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct PayOrderInput {
    pub card: Option<CardData>,
    pub gateway_card: Option<GatewayCard>,
    /// Subscription orders only: keep the card (a gateway token) and charge each renewal with it.
    #[serde(default)]
    pub save_card: bool,
    /// Card payments only: how many installments (see `CheckoutInput`). Left out: the order keeps
    /// the number it already has.
    pub installments: Option<u8>,
    /// For an order created without them (a subscription): how to pay and who pays.
    pub payment_method: Option<String>,
    pub customer_name: Option<String>,
    pub customer_document: Option<String>,
}

/// What the payment plugin asked the checkout to collect, checked: the payer's name and document,
/// and the way to pay.
pub struct Payer {
    pub name: Option<String>,
    pub document: Option<String>,
    pub method: Option<String>,
}

pub fn check_payer(
    methods: &[String],
    requires_document: bool,
    name: Option<&str>,
    document: Option<&str>,
    method: Option<&str>,
    recipient_name: Option<&str>,
) -> Result<Payer> {
    let clean = |v: Option<&str>| v.map(str::trim).filter(|v| !v.is_empty()).map(String::from);
    let method = match (methods.is_empty(), clean(method)) {
        (true, _) => None,
        (false, Some(m)) if methods.contains(&m) => Some(m),
        (false, Some(m)) => {
            return Err(Error::BadRequest(format!(
                "payment_method '{m}' is not offered. Choose one of: {}",
                methods.join(", ")
            )))
        }
        (false, None) => {
            return Err(Error::BadRequest(format!(
                "payment_method is required. Choose one of: {}",
                methods.join(", ")
            )))
        }
    };
    if !requires_document {
        return Ok(Payer { name: None, document: None, method });
    }
    let name = clean(name)
        .or_else(|| clean(recipient_name))
        .filter(|n| n.chars().count() <= 150)
        .ok_or_else(|| Error::BadRequest("customer_name is required for this payment method".to_string()))?;
    let document = document
        .and_then(crate::services::tax_id::normalize)
        .ok_or_else(|| Error::BadRequest("customer_document must be a valid CPF or CNPJ".to_string()))?;
    Ok(Payer { name: Some(name), document: Some(document), method })
}

/// The card of a `credit_card` payment, checked and normalized. Present only when the plugin shows
/// its own card form (`card_form`); then it is required. Anywhere else a card is refused, so the
/// number never goes to a plugin that did not ask for it.
pub fn check_card(
    card_form: bool,
    method: Option<&str>,
    card: Option<CardData>,
) -> Result<Option<CardData>> {
    let wants_card = card_form && method == Some("credit_card");
    let Some(card) = card else {
        return if wants_card {
            Err(Error::BadRequest("card details are required".to_string()))
        } else {
            Ok(None)
        };
    };
    if !wants_card {
        return Err(Error::BadRequest(
            "this payment method does not take card details".to_string(),
        ));
    }

    let number: String = card.number.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if !(12..=19).contains(&number.len()) || !number.chars().all(|c| c.is_ascii_digit()) || !luhn(&number) {
        return Err(Error::BadRequest("the card number is not valid".to_string()));
    }
    let month: u32 = card
        .expiry_month
        .trim()
        .parse()
        .ok()
        .filter(|m| (1..=12).contains(m))
        .ok_or_else(|| Error::BadRequest("the card expiry month is not valid".to_string()))?;
    let year: u32 = card
        .expiry_year
        .trim()
        .parse()
        .ok()
        .map(|y: u32| if y < 100 { 2000 + y } else { y })
        .filter(|y| (2000..=2100).contains(y))
        .ok_or_else(|| Error::BadRequest("the card expiry year is not valid".to_string()))?;
    let cvv = card.cvv.trim().to_string();
    if !(3..=4).contains(&cvv.len()) || !cvv.chars().all(|c| c.is_ascii_digit()) {
        return Err(Error::BadRequest("the card security code is not valid".to_string()));
    }
    let holder = card.holder_name.trim().to_string();
    if holder.is_empty() || holder.chars().count() > 100 {
        return Err(Error::BadRequest("the name on the card is not valid".to_string()));
    }
    let clean = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(String::from);
    let billing_zip = clean(&card.billing_zip).map(|z| z.chars().filter(char::is_ascii_digit).collect::<String>());
    if billing_zip.as_ref().is_some_and(|z| z.len() != 8) {
        return Err(Error::BadRequest("the zip code of the card holder is not valid".to_string()));
    }
    let billing_number = clean(&card.billing_number);
    if billing_number.as_ref().is_some_and(|n| n.chars().count() > 20) {
        return Err(Error::BadRequest("the street number of the card holder is not valid".to_string()));
    }
    let billing_phone = clean(&card.billing_phone).map(|p| p.chars().filter(char::is_ascii_digit).collect::<String>());
    if billing_phone.as_ref().is_some_and(|p| !(10..=13).contains(&p.len())) {
        return Err(Error::BadRequest("the phone of the card holder is not valid".to_string()));
    }
    Ok(Some(CardData {
        holder_name: holder,
        number,
        expiry_month: format!("{month:02}"),
        expiry_year: year.to_string(),
        cvv,
        billing_zip,
        billing_number,
        billing_phone,
    }))
}

fn luhn(number: &str) -> bool {
    let sum: u32 = number
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(10))
        .enumerate()
        .map(|(i, d)| if i % 2 == 1 { let x = d * 2; if x > 9 { x - 9 } else { x } } else { d })
        .sum();
    sum % 10 == 0
}

/// The token of a `credit_card` payment made on the gateway's own fields: required where the plugin
/// uses them, refused anywhere else.
pub fn check_gateway_card(
    token_form: bool,
    method: Option<&str>,
    card: Option<GatewayCard>,
) -> Result<Option<GatewayCard>> {
    let wanted = token_form && method == Some("credit_card");
    match card {
        None if wanted => Err(Error::BadRequest("card details are required".to_string())),
        None => Ok(None),
        Some(_) if !wanted => Err(Error::BadRequest("this payment method does not take card details".to_string())),
        Some(card) => {
            let plain = |v: &str, max: usize| {
                !v.is_empty() && v.len() <= max && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            };
            if !plain(&card.token, 128) || !plain(&card.brand, 30) {
                return Err(Error::BadRequest("card details are not valid".to_string()));
            }
            Ok(Some(card))
        }
    }
}

/// The delivery address for gateways that declared `requires_address`, on top of what the card asked.
fn full_payer_address(shipping_address: &Value, known: Option<PayerAddress>) -> PayerAddress {
    let text = |key: &str| {
        shipping_address
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(String::from)
    };
    let known = known.unwrap_or_default();
    PayerAddress {
        zip: known.zip.or_else(|| extract_dest_zip(shipping_address)),
        number: known.number.or_else(|| text("number")),
        phone: known.phone.or_else(|| text("phone")),
        street: text("street"),
        district: text("district").or_else(|| text("neighborhood")),
        city: text("city"),
        state: text("state"),
    }
}

/// Zip code, street number and phone for the card payment: what the card holder typed, else the
/// delivery address.
fn payer_address(shipping_address: &Value, card: &CardData) -> PayerAddress {
    let text = |key: &str| {
        shipping_address
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(String::from)
    };
    PayerAddress {
        zip: card.billing_zip.clone().or_else(|| extract_dest_zip(shipping_address)),
        number: card.billing_number.clone().or_else(|| text("number")),
        phone: card.billing_phone.clone().or_else(|| text("phone")),
        ..Default::default()
    }
}

/// A card that fails leaves the order awaiting payment with the reason, so the customer can try
/// another card from the order page instead of starting over.
fn payment_failure_notice(err: &Error) -> String {
    let text = match err {
        Error::BadRequest(m) | Error::Message(m) => m.clone(),
        other => other.to_string(),
    };
    text.split_once("failed: ").map(|(_, rest)| rest.to_string()).unwrap_or(text)
}

/// The installments of a payment: only a card payment has them. Returns the option chosen (1x when
/// there is none) from the order total before any fee. `supported`: the plugin that will charge the
/// order declares `supports_installments`; without it more than 1x is refused, so no fee is stored.
fn installment_choice(
    policy: &installments::InstallmentPolicy,
    method: Option<&str>,
    requested: Option<u8>,
    base_total_cents: i64,
    supported: bool,
) -> Result<installments::InstallmentOption> {
    let wanted = if method == Some("credit_card") { requested.unwrap_or(1) } else { 1 };
    installments::ensure_supported(wanted, supported)?;
    installments::choose(policy, base_total_cents, wanted)
}

fn today() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ListOrdersFilter {
    pub status: Option<String>,
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    /// Searches order number, customer e-mail or name.
    pub search: Option<String>,
    /// Sort column: created_at (default), order_number, total_cents, status.
    pub sort: Option<String>,
    /// `asc` or `desc` (default `desc`).
    pub order: Option<String>,
    /// `true`: only orders with customer messages waiting for a reply.
    pub awaiting_reply: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateOrderStatusInput {
    pub status: String,
    /// Only when canceling an order that is still `paid` (not yet in preparation): give the money
    /// back through the payment plugin. On by default; `false` cancels without refunding.
    #[serde(default)]
    pub refund: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateOrderInput {
    pub external_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrderDetail {
    pub id: Uuid,
    pub order_number: String,
    pub external_id: Option<String>,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub customer_email: Option<String>,
    pub status: String,
    pub subtotal_cents: i64,
    pub shipping_cents: i64,
    pub discount_cents: i64,
    pub discount_code: Option<String>,
    pub total_cents: i64,
    /// Card installments chosen (1 = in full) and the fee they added, already inside `total_cents`.
    pub installments: i32,
    pub installment_fee_cents: i64,
    pub shipping_address: Value,
    pub payment_plugin_id: Option<String>,
    pub payment_external_id: Option<String>,
    pub payment_payload: Value,
    pub reservation_expires_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub items: Vec<order_items::Model>,
    pub license_keys: Vec<crate::services::license_keys::LicenseKeyView>,
    /// The invoice an ERP recorded, if any.
    pub invoice: Option<invoices::InvoiceView>,
    pub awaiting_reply: bool,
    pub unread_from_staff: u32,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

/// Projeção pública de item de pedido para o Storefront (nunca expõe `unit_cost_cents`).
#[derive(Clone, Debug, Serialize)]
pub struct StorefrontOrderItem {
    pub id: Uuid,
    pub order_id: Uuid,
    pub variant_id: Uuid,
    pub sku_snapshot: String,
    pub title_snapshot: String,
    pub quantity: i32,
    pub unit_price_cents: i64,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    /// For the theme to show the photo and link to the product. `None` when the product is gone or
    /// no longer on sale (the slug), or has no photo (the image). Filled by `storefront_detail`.
    pub product_slug: Option<String>,
    pub image_url: Option<String>,
}

impl From<order_items::Model> for StorefrontOrderItem {
    fn from(item: order_items::Model) -> Self {
        Self {
            id: item.id,
            order_id: item.order_id,
            variant_id: item.variant_id,
            sku_snapshot: item.sku_snapshot,
            title_snapshot: item.title_snapshot,
            quantity: item.quantity,
            unit_price_cents: item.unit_price_cents,
            created_at: item.created_at,
            product_slug: None,
            image_url: None,
        }
    }
}

/// The customer view of an order, with the current photo and address of each product.
pub async fn storefront_detail(
    db: &DatabaseConnection,
    order: OrderDetail,
) -> Result<StorefrontOrderDetail> {
    let mut detail = StorefrontOrderDetail::from(order);
    let variants = product_variants::Entity::find()
        .filter(product_variants::Column::Id.is_in(detail.items.iter().map(|i| i.variant_id)))
        .all(db)
        .await?;
    let product_ids: Vec<Uuid> = variants.iter().map(|v| v.product_id).collect();
    let slugs: HashMap<Uuid, String> = products::Entity::find()
        .filter(products::Column::Id.is_in(product_ids.clone()))
        .filter(products::Column::Status.eq("active"))
        .all(db)
        .await?
        .into_iter()
        .map(|p| (p.id, p.slug))
        .collect();
    let mut images: HashMap<Uuid, String> = HashMap::new();
    for image in product_images::Entity::find()
        .filter(product_images::Column::ProductId.is_in(product_ids))
        .order_by_asc(product_images::Column::Position)
        .all(db)
        .await?
    {
        images.entry(image.product_id).or_insert(image.url);
    }
    for item in &mut detail.items {
        let Some(variant) = variants.iter().find(|v| v.id == item.variant_id) else {
            continue;
        };
        item.product_slug = slugs.get(&variant.product_id).cloned();
        item.image_url = variant
            .image_url
            .clone()
            .filter(|url| !url.trim().is_empty())
            .or_else(|| images.get(&variant.product_id).cloned());
    }
    Ok(detail)
}

/// Projeção pública de pedido para o Storefront (nunca expõe `external_id` nem custos dos itens).
#[derive(Clone, Debug, Serialize)]
pub struct StorefrontOrderDetail {
    pub id: Uuid,
    pub order_number: String,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub customer_email: Option<String>,
    pub status: String,
    pub subtotal_cents: i64,
    pub shipping_cents: i64,
    pub discount_cents: i64,
    pub discount_code: Option<String>,
    pub total_cents: i64,
    /// Card installments chosen (1 = in full) and the fee they added, already inside `total_cents`.
    pub installments: i32,
    pub installment_fee_cents: i64,
    pub shipping_address: Value,
    pub payment_plugin_id: Option<String>,
    pub payment_external_id: Option<String>,
    pub payment_payload: Value,
    pub reservation_expires_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub items: Vec<StorefrontOrderItem>,
    pub license_keys: Vec<crate::services::license_keys::LicenseKeyView>,
    /// Only an authorized or canceled invoice.
    pub invoice: Option<invoices::InvoiceView>,
    pub awaiting_reply: bool,
    pub unread_from_staff: u32,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

impl From<OrderDetail> for StorefrontOrderDetail {
    fn from(o: OrderDetail) -> Self {
        Self {
            id: o.id,
            order_number: o.order_number,
            customer_id: o.customer_id,
            customer_name: o.customer_name,
            customer_email: o.customer_email,
            status: o.status,
            subtotal_cents: o.subtotal_cents,
            shipping_cents: o.shipping_cents,
            discount_cents: o.discount_cents,
            discount_code: o.discount_code,
            total_cents: o.total_cents,
            installments: o.installments,
            installment_fee_cents: o.installment_fee_cents,
            shipping_address: o.shipping_address,
            payment_plugin_id: o.payment_plugin_id,
            payment_external_id: o.payment_external_id,
            payment_payload: o.payment_payload,
            reservation_expires_at: o.reservation_expires_at,
            items: o.items.into_iter().map(Into::into).collect(),
            // The customer never needs a revoked key again.
            license_keys: o.license_keys.into_iter().filter(|k| !k.revoked).collect(),
            invoice: o.invoice.filter(|i| i.visible_to_customer()),
            awaiting_reply: o.awaiting_reply,
            unread_from_staff: o.unread_from_staff,
            created_at: o.created_at,
            updated_at: o.updated_at,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PaginatedOrders {
    pub items: Vec<OrderDetail>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PaginatedStorefrontOrders {
    pub items: Vec<StorefrontOrderDetail>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

impl From<PaginatedOrders> for PaginatedStorefrontOrders {
    fn from(p: PaginatedOrders) -> Self {
        Self {
            items: p.items.into_iter().map(Into::into).collect(),
            page: p.page,
            per_page: p.per_page,
            total: p.total,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DashboardStats {
    pub total_products: u64,
    pub active_products: u64,
    pub total_orders: u64,
    pub pending_payment_orders: u64,
    pub paid_orders: u64,
    pub paid_revenue_cents: i64,
    pub low_stock_variants: u64,
}

pub(crate) fn generate_order_number() -> String {
    let date = Utc::now().format("%Y%m%d");
    let suffix = Uuid::new_v4().simple().to_string();
    format!("OX-{}-{}", date, suffix[..6].to_uppercase())
}

async fn hydrate_orders(
    db: &DatabaseConnection,
    rows: Vec<orders::Model>,
) -> Result<Vec<OrderDetail>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }

    let order_ids: Vec<Uuid> = rows.iter().map(|o| o.id).collect();
    let all_items = order_items::Entity::find()
        .filter(order_items::Column::OrderId.is_in(order_ids.iter().copied()))
        .order_by_asc(order_items::Column::CreatedAt)
        .all(db)
        .await?;

    let mut keys_by_order = crate::services::license_keys::list_for_orders(db, &order_ids).await?;

    let mut invoices_by_order = invoices::of_orders(db, &order_ids).await?;

    let mut items_by_order: HashMap<Uuid, Vec<order_items::Model>> = HashMap::new();
    for item in all_items {
        items_by_order.entry(item.order_id).or_default().push(item);
    }

    let customer_ids: Vec<Uuid> = rows.iter().filter_map(|o| o.customer_id).collect();
    let mut customers_by_id: HashMap<Uuid, (String, String)> = HashMap::new();
    if !customer_ids.is_empty() {
        for u in users::Entity::find()
            .filter(users::Column::Id.is_in(customer_ids))
            .all(db)
            .await?
        {
            customers_by_id.insert(u.id, (u.name, u.email));
        }
    }

    let mut unread_from_staff: HashMap<Uuid, u32> = HashMap::new();
    let mut awaiting: HashSet<Uuid> = HashSet::new();
    for m in order_messages::Entity::find()
        .filter(order_messages::Column::OrderId.is_in(rows.iter().map(|o| o.id)))
        .all(db)
        .await?
    {
        if m.needs_reply {
            awaiting.insert(m.order_id);
        }
        if m.from_staff && m.read_at.is_none() {
            *unread_from_staff.entry(m.order_id).or_default() += 1;
        }
    }

    Ok(rows
        .into_iter()
        .map(|o| OrderDetail {
            awaiting_reply: awaiting.contains(&o.id),
            unread_from_staff: unread_from_staff.get(&o.id).copied().unwrap_or(0),
            items: items_by_order.remove(&o.id).unwrap_or_default(),
            license_keys: keys_by_order.remove(&o.id).unwrap_or_default(),
            invoice: invoices_by_order.remove(&o.id),
            id: o.id,
            order_number: o.order_number,
            external_id: o.external_id,
            // A guest has no account: use what the order itself recorded.
            customer_name: o
                .customer_id
                .and_then(|cid| customers_by_id.get(&cid).map(|c| c.0.clone()))
                .or(o.customer_name),
            customer_email: o
                .customer_id
                .and_then(|cid| customers_by_id.get(&cid).map(|c| c.1.clone()))
                .or(o.customer_email),
            customer_id: o.customer_id,
            status: o.status,
            subtotal_cents: o.subtotal_cents,
            shipping_cents: o.shipping_cents,
            discount_cents: o.discount_cents,
            discount_code: o.discount_code,
            total_cents: o.total_cents,
            installments: o.installments,
            installment_fee_cents: o.installment_fee_cents,
            shipping_address: o.shipping_address,
            payment_plugin_id: o.payment_plugin_id,
            payment_external_id: o.payment_external_id,
            payment_payload: o.payment_payload,
            reservation_expires_at: o.reservation_expires_at,
            created_at: o.created_at,
            updated_at: o.updated_at,
        })
        .collect())
}

/// Extrai o código postal de destino a partir do JSON `shipping_address`.
pub fn extract_dest_zip(shipping_address: &Value) -> Option<String> {
    ["zip", "postal_code", "cep"]
        .into_iter()
        .find_map(|key| shipping_address.get(key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .map(str::to_string)
}

/// Produto digital: não há estoque a reservar, baixar ou devolver, nem frete.
async fn is_digital_product<C: sea_orm::ConnectionTrait>(db: &C, product_id: Uuid) -> Result<bool> {
    Ok(products::Entity::find_by_id(product_id)
        .one(db)
        .await?
        .is_some_and(|p| p.product_type == "digital"))
}

/// Resolve o valor de frete em centavos exclusivamente a partir das cotações do servidor.
/// Sem plugins de frete ativos e sem código enviado, retorna `0`.
/// Qualquer código desconhecido (ou ausente quando há plugin ativo) retorna `400 BadRequest`.
pub fn select_shipping_cents(
    has_active_plugins: bool,
    quotes: &[PluginShippingQuote],
    service_code: Option<&str>,
    plugin_slug: Option<&str>,
) -> Result<i64> {
    let code = service_code.map(str::trim).filter(|s| !s.is_empty());
    let slug = plugin_slug.map(str::trim).filter(|s| !s.is_empty());

    if !has_active_plugins {
        if let Some(c) = code {
            return Err(Error::BadRequest(format!(
                "unknown shipping_service_code '{c}'"
            )));
        }
        return Ok(0);
    }

    // Every plugin failed: there was nothing to choose from.
    if !quotes.is_empty() && quotes.iter().all(|q| q.message.is_some()) {
        return Err(plugins::manager::shipping_unavailable());
    }

    let Some(c) = code else {
        return Err(Error::BadRequest(
            "shipping_service_code is required".to_string(),
        ));
    };

    let matched = quotes
        .iter()
        .filter(|q| slug.is_none_or(|s| q.plugin_slug == s))
        .flat_map(|q| q.rates.iter())
        .find(|r| r.service_code == c);

    match matched {
        Some(rate) => {
            if rate.price_cents < 0 {
                return Err(Error::string("shipping plugin returned negative price"));
            }
            Ok(rate.price_cents)
        }
        // The plugin that should have quoted this service failed: not the shopper's mistake.
        None if quotes
            .iter()
            .any(|q| slug.is_none_or(|s| q.plugin_slug == s) && q.message.is_some()) =>
        {
            Err(plugins::manager::shipping_unavailable())
        }
        None => Err(Error::BadRequest(format!(
            "unknown shipping_service_code '{c}'"
        ))),
    }
}

/// Calcula o total do pedido em centavos a partir de valores exclusivamente calculados no servidor.
pub fn compute_checkout_total(
    subtotal_cents: i64,
    shipping_cents: i64,
    server_discount_cents: i64,
) -> i64 {
    (subtotal_cents + shipping_cents - server_discount_cents.max(0)).max(0)
}

/// Converte um carrinho em pedido usando transação SQL com `SELECT ... FOR UPDATE`
/// para reservar estoque sem risco de overselling, e inicia o pagamento no provider escolhido.
pub async fn checkout_from_cart(
    ctx: &AppContext,
    input: CheckoutInput,
    authenticated_customer_id: Option<Uuid>,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    // Reject obsolete cart lines before calling payment or shipping plugins.
    let pre_cart = carts::Entity::find_by_id(input.cart_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if authenticated_customer_id.is_some_and(|id| pre_cart.customer_id.is_some_and(|owner| owner != id))
    {
        return Err(Error::NotFound);
    }

    let mut pre_items = cart_items::Entity::find()
        .filter(cart_items::Column::CartId.eq(pre_cart.id))
        .all(&ctx.db)
        .await?;

    if pre_items.is_empty() {
        return Err(Error::BadRequest("cart is empty".to_string()));
    }
    pre_items.sort_by_key(|item| item.variant_id);

    // Only physical items are shipped. A cart of digital products needs no address and no shipping.
    let pre_variant_ids: Vec<Uuid> = pre_items.iter().map(|i| i.variant_id).collect();
    let pre_variants = product_variants::Entity::find()
        .filter(product_variants::Column::Id.is_in(pre_variant_ids))
        .all(&ctx.db)
        .await?;
    let pre_products = products::Entity::find()
        .filter(products::Column::Id.is_in(pre_variants.iter().map(|v| v.product_id).collect::<Vec<_>>()))
        .all(&ctx.db)
        .await?;
    // Prices are amounts in the store currency, so the charge always uses it.
    let settings = store_settings::get_settings(ctx).await?;
    if pre_products.iter().any(|p| p.product_type == AFFILIATE_PRODUCT_TYPE) {
        return Err(affiliate_cart_error(&settings.default_locale));
    }
    let cart_currency = settings.default_currency;

    let provider_slug = input
        .payment_plugin_id
        .unwrap_or_else(|| "pix-mock".to_string());
    let (provider, canonical_slug, provider_config) =
        plugins::manager::resolve_payment_provider(ctx, &provider_slug).await?;
    let requirements = plugins::manager::payment_requirements(ctx, &canonical_slug).await?;
    // The store may want the document for invoices even when the gateway does not.
    let collect_document = requirements.requires_document || settings.require_customer_document;
    let payer = check_payer(
        &requirements.methods,
        collect_document,
        input.customer_name.as_deref(),
        input.customer_document.as_deref(),
        input.payment_method.as_deref(),
        input.shipping_address.get("recipient_name").and_then(Value::as_str),
    )?;
    let card = check_card(requirements.card_form, payer.method.as_deref(), input.card.clone())?;
    let gateway_card = check_gateway_card(requirements.card_token_form, payer.method.as_deref(), input.gateway_card.clone())?;
    let payer_address = card.as_ref().map(|c| payer_address(&input.shipping_address, c));
    let payer_address = if requirements.requires_address {
        Some(full_payer_address(&input.shipping_address, payer_address))
    } else {
        payer_address
    };
    let installment_policy = installments::load_policy(ctx).await?;

    let digital_products: HashSet<Uuid> = pre_products
        .into_iter()
        .filter(|p| p.product_type == "digital")
        .map(|p| p.id)
        .collect();
    let digital_variants: std::collections::HashSet<Uuid> = pre_variants
        .iter()
        .filter(|v| digital_products.contains(&v.product_id))
        .map(|v| v.id)
        .collect();
    let ships_anything = pre_items.iter().any(|i| !digital_variants.contains(&i.variant_id));

    let (shipping_cents, quoted_snapshot) = if !ships_anything {
        (select_shipping_cents(false, &[], None, None)?, None)
    } else if plugins::manager::has_active_shipping_plugins(ctx).await? {
            let dest_zip = extract_dest_zip(&input.shipping_address).ok_or_else(|| {
                Error::BadRequest(
                    "shipping_address.zip is required to calculate shipping".to_string(),
                )
            })?;

            let variant_ids: Vec<Uuid> = pre_items.iter().map(|i| i.variant_id).collect();
            let variants = product_variants::Entity::find()
                .filter(product_variants::Column::Id.is_in(variant_ids))
                .all(&ctx.db)
                .await?;
            let variant_map: HashMap<Uuid, product_variants::Model> =
                variants.into_iter().map(|v| (v.id, v)).collect();

            let mut shipping_items = Vec::with_capacity(pre_items.len());
            let mut snapshot = Vec::with_capacity(pre_items.len());
            for item in pre_items.iter().filter(|i| !digital_variants.contains(&i.variant_id)) {
                let variant = variant_map
                    .get(&item.variant_id)
                    .ok_or_else(|| Error::BadRequest("variant no longer exists".to_string()))?;
                shipping_items.push(ShippingItem {
                    sku: variant.sku.clone(),
                    quantity: item.quantity,
                    weight_grams: variant.weight_grams.max(0),
                });
                snapshot.push((item.variant_id, item.quantity));
            }

            let (has_plugins, quotes) = plugins::manager::calculate_shipping_rates_for_checkout(
                ctx,
                &dest_zip,
                shipping_items,
            )
            .await?;
            let cents = select_shipping_cents(
                has_plugins,
                &quotes,
                input.shipping_service_code.as_deref(),
                input.shipping_plugin_slug.as_deref(),
            )?;
            (cents, Some(snapshot))
        } else {
            let cents = select_shipping_cents(
                false,
                &[],
                input.shipping_service_code.as_deref(),
                input.shipping_plugin_slug.as_deref(),
            )?;
            (cents, None)
        };

    // Inicia transação ACID para travar variantes e reservar estoque
    let txn = ctx.db.begin().await?;

    let cart = carts::Entity::find_by_id(input.cart_id)
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut raw_items = cart_items::Entity::find()
        .filter(cart_items::Column::CartId.eq(cart.id))
        .all(&txn)
        .await?;

    if raw_items.is_empty() {
        return Err(Error::BadRequest("cart is empty".to_string()));
    }

    // A signed-in customer cannot order with another customer's cart.
    if authenticated_customer_id.is_some_and(|id| cart.customer_id.is_some_and(|owner| owner != id))
    {
        return Err(Error::NotFound);
    }
    // A line outside the limits would make the order total wrong.
    if raw_items
        .iter()
        .any(|item| !(1..=super::cart::MAX_QUANTITY).contains(&item.quantity))
    {
        return Err(Error::BadRequest("invalid quantity in the cart".to_string()));
    }

    // Ordenação determinística por variant_id evita deadlocks em checkouts concorrentes
    raw_items.sort_by_key(|item| item.variant_id);

    // Garante que o carrinho não foi alterado entre a cotação de frete e o lock da transação
    if let Some(expected) = quoted_snapshot {
        let current: Vec<(Uuid, i32)> = raw_items
            .iter()
            .map(|item| (item.variant_id, item.quantity))
            .collect();
        if current != expected {
            return Err(Error::BadRequest(
                "cart changed during checkout; please retry".to_string(),
            ));
        }
    }

    let now = Utc::now().fixed_offset();
    let order_id = Uuid::new_v4();
    let mut subtotal_cents: i64 = 0;
    let mut discount_lines: Vec<(Uuid, i64)> = Vec::with_capacity(raw_items.len());
    let mut snapshots: Vec<(Uuid, String, String, i32, i64, Option<i64>)> =
        Vec::with_capacity(raw_items.len());
    let mut stock_events: Vec<Value> = Vec::with_capacity(raw_items.len());

    for item in &raw_items {
        // SELECT ... FOR UPDATE na linha da variação (bloqueio pessimista contra overselling)
        let variant = product_variants::Entity::find_by_id(item.variant_id)
            .lock_exclusive()
            .one(&txn)
            .await?
            .ok_or_else(|| Error::BadRequest("variant no longer exists".to_string()))?;

        let product = products::Entity::find_by_id(variant.product_id)
            .lock_shared()
            .one(&txn)
            .await?
            .ok_or_else(|| Error::BadRequest("product no longer exists".to_string()))?;

        if product.status != "active" {
            return Err(Error::BadRequest(format!(
                "product '{}' is not active",
                product.title
            )));
        }

        if product.product_type == AFFILIATE_PRODUCT_TYPE {
            return Err(affiliate_cart_error(&settings.default_locale));
        }

        // It may have been in the cart before the owner hid its price.
        if product.price_on_request {
            return Err(Error::BadRequest(format!(
                "the price of '{}' is on request",
                product.title
            )));
        }

        // It may have been in the cart before the owner switched it to subscription only.
        if product.subscription_only {
            return Err(Error::BadRequest(format!(
                "product '{}' is sold by subscription only",
                product.title
            )));
        }

        // A digital product has no stock to reserve: nothing can be oversold.
        if product.product_type == "digital" {
            let unit_price_cents = variant.price_cents;
            subtotal_cents += unit_price_cents * i64::from(item.quantity);
            snapshots.push((
                item.variant_id,
                variant.sku.clone(),
                format!("{} - {}", product.title, variant.title),
                item.quantity,
                unit_price_cents,
                variant.cost_cents,
            ));
            continue;
        }

        let available = variant.available_stock();
        if item.quantity > available {
            return Err(Error::BadRequest(format!(
                "insufficient stock for SKU '{}': requested {}, available {available}",
                variant.sku, item.quantity
            )));
        }

        let stock_qty = variant.stock_quantity;
        let reserved_before = variant.reserved_quantity;
        let new_reserved = reserved_before + item.quantity;
        let unit_price_cents = variant.price_cents;
        let unit_cost_cents = variant.cost_cents;
        let title_snapshot = format!("{} - {}", product.title, variant.title);
        let sku_snapshot = variant.sku.clone();
        let product_id = variant.product_id;

        let mut active_variant: product_variants::ActiveModel = variant.into();
        active_variant.reserved_quantity = Set(new_reserved);
        active_variant.updated_at = Set(now);
        let updated_variant = active_variant.update(&txn).await?;

        stock_events.push(json!({
            "variant_id": updated_variant.id,
            "product_id": product_id,
            "sku": sku_snapshot.clone(),
            "previous_stock_quantity": stock_qty,
            "stock_quantity": updated_variant.stock_quantity,
            "previous_reserved_quantity": reserved_before,
            "reserved_quantity": updated_variant.reserved_quantity,
            "available_stock": updated_variant.available_stock(),
            "reason": "order_reserved",
        }));

        audit::record_stock_change(
            &txn,
            actor,
            StockChangeEntry {
                variant_id: item.variant_id,
                product_id,
                sku: &sku_snapshot,
                reason: "checkout_reservation",
                stock_before: stock_qty,
                stock_after: stock_qty,
                reserved_before,
                reserved_after: new_reserved,
                order_id: Some(order_id),
            },
        )
        .await?;

        subtotal_cents += unit_price_cents * i64::from(item.quantity);
        discount_lines.push((product_id, unit_price_cents * i64::from(item.quantity)));
        snapshots.push((
            item.variant_id,
            sku_snapshot,
            title_snapshot,
            item.quantity,
            unit_price_cents,
            unit_cost_cents,
        ));
    }

    // Aplica e consome cupom atomicamente com SELECT ... FOR UPDATE (previne race condition em max_uses).
    // Descontos vêm exclusivamente de cupons avaliados no servidor; qualquer desconto enviado pelo cliente é ignorado.
    let requested_coupon = input
        .coupon_code
        .as_deref()
        .or(cart.discount_code.as_deref())
        .map(discounts::normalize_code)
        .filter(|s| !s.is_empty());

    let mut applied_discount_cents: i64 = 0;
    let mut applied_discount_code: Option<String> = None;

    if let Some(code) = requested_coupon {
        let discount = discounts_model::Entity::find()
            .filter(discounts_model::Column::Code.eq(&code))
            .lock_exclusive()
            .one(&txn)
            .await?
            .ok_or_else(|| Error::BadRequest(format!("coupon '{code}' not found")))?;

        let computed =
            discounts::evaluate_for_cart(&txn, &discount, &discount_lines, shipping_cents).await?;
        // Same transaction and same row lock as the use count: two checkouts of one buyer cannot
        // both pass. The buyer is the signed-in customer, else the e-mail of the order.
        let buyer = discounts::Buyer::new(authenticated_customer_id, input.customer_email.as_deref());
        discounts::enforce_buyer_rules(&txn, &discount, &buyer).await?;
        let new_uses = discount.uses_count + 1;
        let canonical_code = discount.code.clone();

        let mut active_discount: discounts_model::ActiveModel = discount.into();
        active_discount.uses_count = Set(new_uses);
        active_discount.updated_at = Set(now);
        active_discount.update(&txn).await?;

        applied_discount_cents = computed;
        applied_discount_code = Some(canonical_code);
    }

    let base_total_cents = compute_checkout_total(subtotal_cents, shipping_cents, applied_discount_cents);
    // The fee of the installments is part of what is charged: the order total includes it.
    let installment = installment_choice(
        &installment_policy,
        payer.method.as_deref(),
        input.installments,
        base_total_cents,
        requirements.supports_installments,
    )?;
    let total_cents = installment.total_cents;
    let order_number = generate_order_number();
    // Only a signed-in checkout goes to an account: knowing a cart id is not being its owner.
    let customer_id = authenticated_customer_id;
    let expires_at = (Utc::now() + Duration::minutes(RESERVATION_TTL_MINUTES)).fixed_offset();

    orders::ActiveModel {
        id: Set(order_id),
        order_number: Set(order_number.clone()),
        customer_id: Set(customer_id),
        customer_email: Set(input.customer_email.clone()),
        status: Set("pending_payment".to_string()),
        subtotal_cents: Set(subtotal_cents),
        shipping_cents: Set(shipping_cents),
        discount_cents: Set(applied_discount_cents),
        discount_code: Set(applied_discount_code.clone()),
        total_cents: Set(total_cents),
        installments: Set(i32::from(installment.installments)),
        installment_fee_cents: Set(installment.fee_cents),
        shipping_address: Set(input.shipping_address),
        payment_plugin_id: Set(Some(canonical_slug.clone())),
        customer_name: Set(payer.name.clone()),
        customer_document: Set(payer.document.clone()),
        payment_method: Set(payer.method.clone()),
        payment_external_id: Set(None),
        external_id: Set(None),
        payment_payload: Set(json!({})),
        reservation_expires_at: Set(Some(expires_at)),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&txn)
    .await?;

    if input.marketing_opt_in {
        match (customer_id, input.customer_email.as_deref()) {
            (Some(id), _) => {
                marketing::record(&txn, id, true, marketing::Origin::Checkout, Some(order_id)).await?
            }
            (None, Some(email)) => marketing::record_guest(&txn, order_id, email).await?,
            (None, None) => {}
        }
    }

    let mut order_items_payload: Vec<Value> = Vec::with_capacity(snapshots.len());
    for (variant_id, sku_snapshot, title_snapshot, quantity, unit_price_cents, unit_cost_cents) in
        snapshots
    {
        // Snapshot de custo (`unit_cost_cents`) fica restrito ao banco/admin — nunca vai em eventos/webhooks.
        order_items_payload.push(json!({
            "variant_id": variant_id,
            "sku": sku_snapshot,
            "title": title_snapshot,
            "quantity": quantity,
            "unit_price_cents": unit_price_cents,
        }));
        order_items::ActiveModel {
            id: Set(Uuid::new_v4()),
            order_id: Set(order_id),
            variant_id: Set(variant_id),
            sku_snapshot: Set(sku_snapshot),
            title_snapshot: Set(title_snapshot),
            quantity: Set(quantity),
            unit_price_cents: Set(unit_price_cents),
            unit_cost_cents: Set(unit_cost_cents),
            created_at: Set(now),
        }
        .insert(&txn)
        .await?;
    }

    audit::record(
        &txn,
        actor,
        "order.create",
        "order",
        order_id.to_string(),
        json!({
            "order_number": order_number,
            "status": { "before": Value::Null, "after": "pending_payment" },
            "subtotal_cents": subtotal_cents,
            "shipping_cents": shipping_cents,
            "discount_cents": applied_discount_cents,
            "discount_code": applied_discount_code,
            "total_cents": total_cents,
            "installments": installment.installments,
            "installment_fee_cents": installment.fee_cents,
        }),
    )
    .await?;

    // Limpa os itens e o cupom do carrinho após gerar o pedido
    cart_items::Entity::delete_many()
        .filter(cart_items::Column::CartId.eq(cart.id))
        .exec(&txn)
        .await?;

    let mut active_cart: carts::ActiveModel = cart.into();
    active_cart.discount_code = Set(None);
    active_cart.updated_at = Set(now);
    active_cart.update(&txn).await?;

    for mut stock_payload in stock_events {
        if let Some(obj) = stock_payload.as_object_mut() {
            obj.insert("order_id".to_string(), json!(order_id));
        }
        let variant_id = stock_payload["variant_id"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .unwrap_or(order_id);
        events::publish(
            &txn,
            DomainEventInput::new(
                events::STOCK_CHANGED,
                "product_variant",
                variant_id,
                stock_payload,
            ),
        )
        .await?;
    }

    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_CREATED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "status": "pending_payment",
                "subtotal_cents": subtotal_cents,
                "shipping_cents": shipping_cents,
                "discount_cents": applied_discount_cents,
                "discount_code": applied_discount_code,
                "total_cents": total_cents,
                "installments": installment.installments,
                "installment_fee_cents": installment.fee_cents,
                "currency": cart_currency,
                "payment_plugin_id": canonical_slug,
                "items": order_items_payload,
                "created_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;

    txn.commit().await?;

    // Chama o PaymentProvider fora da transação de banco para não segurar locks durante I/O externo
    let had_card = card.is_some() || gateway_card.is_some();
    let method = payer.method.clone();
    let created = provider
        .create_payment(
            OrderPaymentContext {
                order_id,
                order_number,
                total_cents,
                installments: installment.installments,
                installment_fee_cents: installment.fee_cents,
                currency: cart_currency,
                customer_email: input.customer_email,
                // The gateway only gets the payer when it asked for it.
                customer_name: payer.name.filter(|_| requirements.requires_document),
                customer_document: payer.document.filter(|_| requirements.requires_document),
                payment_method: payer.method,
                today: today(),
                card,
                gateway_card,
                remote_ip: input.remote_ip,
                payer_address,
                save_card: false,
                card_token: None,
            },
            provider_config,
        )
        .await;
    let intent = match created {
        Ok(intent) => intent,
        Err(err) if had_card => {
            record_payment_notice(ctx, order_id, method.as_deref(), &err).await?;
            return get_order_by_id(ctx, order_id).await;
        }
        Err(err) => return Err(err),
    };

    let saved = orders::Entity::find_by_id(order_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut active_order: orders::ActiveModel = saved.into();
    active_order.payment_external_id = Set(Some(intent.external_id));
    active_order.payment_payload = Set(intent.payload);
    active_order.updated_at = Set(Utc::now().fixed_offset());
    active_order.update(&ctx.db).await?;

    get_order_by_id(ctx, order_id).await
}

/// Keeps why the card was refused on the order, so the order page can show it next to the form.
async fn record_payment_notice(
    ctx: &AppContext,
    order_id: Uuid,
    method: Option<&str>,
    err: &Error,
) -> Result<()> {
    orders::Entity::update_many()
        .col_expr(
            orders::Column::PaymentPayload,
            Expr::value(json!({ "method": method, "notice": payment_failure_notice(err) })),
        )
        .col_expr(orders::Column::UpdatedAt, Expr::value(Utc::now().fixed_offset()))
        .filter(orders::Column::Id.eq(order_id))
        .filter(orders::Column::PaymentExternalId.is_null())
        .exec(&ctx.db)
        .await?;
    Ok(())
}

/// Gera a cobrança de um pedido pendente que ficou sem ela (o gateway falhou no checkout).
/// Uma cobrança existente nunca é substituída: o webhook da antiga deixaria de ser reconhecido.
pub async fn resume_payment(
    ctx: &AppContext,
    order_id: Uuid,
    customer_email: String,
    input: PayOrderInput,
    remote_ip: Option<String>,
) -> Result<OrderDetail> {
    let order = orders::Entity::find_by_id(order_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let expired = order
        .reservation_expires_at
        .is_some_and(|at| at <= Utc::now().fixed_offset());
    if order.status != "pending_payment" || expired {
        return Err(Error::BadRequest(
            "this order can no longer be paid".to_string(),
        ));
    }
    if order.payment_external_id.is_some() {
        return get_order_by_id(ctx, order_id).await;
    }

    let slug = order
        .payment_plugin_id
        .clone()
        .unwrap_or_else(|| "pix-mock".to_string());
    let (provider, canonical_slug, provider_config) =
        plugins::manager::resolve_payment_provider(ctx, &slug).await?;
    let requirements = plugins::manager::payment_requirements(ctx, &canonical_slug).await?;
    let mut order = order;
    let missing_method = !requirements.methods.is_empty() && order.payment_method.is_none();
    let collect_document = requirements.requires_document
        || store_settings::get_settings(ctx).await?.require_customer_document;
    let missing_payer = collect_document && order.customer_document.is_none();
    if missing_method || missing_payer {
        let payer = check_payer(
            &requirements.methods,
            collect_document,
            input.customer_name.as_deref().or(order.customer_name.as_deref()),
            input.customer_document.as_deref(),
            order.payment_method.as_deref().or(input.payment_method.as_deref()),
            None,
        )?;
        let mut active: orders::ActiveModel = order.into();
        active.payment_method = Set(payer.method);
        active.customer_name = Set(payer.name);
        active.customer_document = Set(payer.document);
        order = active.update(&ctx.db).await?;
    }
    let card = check_card(requirements.card_form, order.payment_method.as_deref(), input.card)?;
    let gateway_card = check_gateway_card(requirements.card_token_form, order.payment_method.as_deref(), input.gateway_card)?;
    let payer_address = card.as_ref().map(|c| payer_address(&order.shipping_address, c));
    let payer_address = if requirements.requires_address {
        Some(full_payer_address(&order.shipping_address, payer_address))
    } else {
        payer_address
    };
    let had_card = card.is_some() || gateway_card.is_some();
    let method = order.payment_method.clone();
    let save_card = input.save_card
        && card.is_some()
        && subscriptions::of_order(ctx, order_id).await?.is_some();
    let saved_ip = remote_ip.clone();
    let currency = store_settings::get_settings(ctx).await?.default_currency;

    // The fee is part of the total, so the choice starts from the total without it.
    let policy = installments::load_policy(ctx).await?;
    let base_total_cents = order.total_cents - order.installment_fee_cents;
    let installment = installment_choice(
        &policy,
        order.payment_method.as_deref(),
        Some(input.installments.unwrap_or_else(|| u8::try_from(order.installments).unwrap_or(1))),
        base_total_cents,
        requirements.supports_installments,
    )?;
    let order = if i64::from(installment.installments) != i64::from(order.installments)
        || installment.fee_cents != order.installment_fee_cents
    {
        let mut active: orders::ActiveModel = order.into();
        active.total_cents = Set(installment.total_cents);
        active.installments = Set(i32::from(installment.installments));
        active.installment_fee_cents = Set(installment.fee_cents);
        active.updated_at = Set(Utc::now().fixed_offset());
        active.update(&ctx.db).await?
    } else {
        order
    };
    let created = provider
        .create_payment(
            OrderPaymentContext {
                order_id,
                order_number: order.order_number,
                total_cents: order.total_cents,
                installments: installment.installments,
                installment_fee_cents: installment.fee_cents,
                currency,
                customer_email: Some(customer_email),
                customer_name: order.customer_name.filter(|_| requirements.requires_document),
                customer_document: order.customer_document.filter(|_| requirements.requires_document),
                payment_method: order.payment_method,
                today: today(),
                card,
                gateway_card,
                remote_ip,
                payer_address,
                save_card,
                card_token: None,
            },
            provider_config,
        )
        .await;
    let intent = match created {
        Ok(intent) => intent,
        Err(err) if had_card => {
            record_payment_notice(ctx, order_id, method.as_deref(), &err).await?;
            return get_order_by_id(ctx, order_id).await;
        }
        Err(err) => return Err(err),
    };

    if save_card {
        if let Some(token) = &intent.card_token {
            subscriptions::save_card(ctx, order_id, &canonical_slug, token, saved_ip).await?;
        }
    }

    // Só grava se ninguém gravou antes: em chamadas concorrentes vale a primeira cobrança.
    orders::Entity::update_many()
        .col_expr(orders::Column::PaymentExternalId, Expr::value(intent.external_id))
        .col_expr(orders::Column::PaymentPayload, Expr::value(intent.payload))
        .col_expr(orders::Column::UpdatedAt, Expr::value(Utc::now().fixed_offset()))
        .filter(orders::Column::Id.eq(order_id))
        .filter(orders::Column::PaymentExternalId.is_null())
        .exec(&ctx.db)
        .await?;

    get_order_by_id(ctx, order_id).await
}

/// Charges a renewal order with the subscription's saved card, with nobody at the screen. It tries
/// once: the order is marked before the gateway is called, so a crash can never charge twice. After a
/// refusal the customer pays from the order page.
pub async fn charge_saved_card(
    ctx: &AppContext,
    order: orders::Model,
    token: CardToken,
    remote_ip: Option<String>,
) -> Result<()> {
    if order.payment_external_id.is_some() || order.payment_payload.get("auto_charge").is_some() {
        return Ok(());
    }
    let marked = orders::Entity::update_many()
        .col_expr(
            orders::Column::PaymentPayload,
            Expr::value(json!({ "method": "credit_card", "auto_charge": true })),
        )
        .col_expr(orders::Column::UpdatedAt, Expr::value(Utc::now().fixed_offset()))
        .filter(orders::Column::Id.eq(order.id))
        .filter(orders::Column::UpdatedAt.eq(order.updated_at))
        .filter(orders::Column::PaymentExternalId.is_null())
        .exec(&ctx.db)
        .await?;
    if marked.rows_affected == 0 {
        return Ok(());
    }
    let slug = order.payment_plugin_id.clone().unwrap_or_default();
    let (provider, _, provider_config) =
        plugins::manager::resolve_payment_provider(ctx, &slug).await?;
    let currency = store_settings::get_settings(ctx).await?.default_currency;
    let gives_payer = plugins::manager::payment_requirements(ctx, &slug).await?.requires_document;
    let created = provider
        .create_payment(
            OrderPaymentContext {
                order_id: order.id,
                order_number: order.order_number,
                total_cents: order.total_cents,
                installments: 1,
                installment_fee_cents: 0,
                currency,
                customer_email: order.customer_email,
                customer_name: order.customer_name.filter(|_| gives_payer),
                customer_document: order.customer_document.filter(|_| gives_payer),
                payment_method: Some("credit_card".to_string()),
                today: today(),
                card: None,
                gateway_card: None,
                remote_ip,
                payer_address: None,
                save_card: false,
                card_token: Some(token),
            },
            provider_config,
        )
        .await;
    match created {
        Ok(intent) => {
            let mut payload = intent.payload;
            if let Some(object) = payload.as_object_mut() {
                object.insert("auto_charge".to_string(), json!(true));
            }
            orders::Entity::update_many()
                .col_expr(orders::Column::PaymentExternalId, Expr::value(intent.external_id))
                .col_expr(orders::Column::PaymentPayload, Expr::value(payload))
                .col_expr(orders::Column::UpdatedAt, Expr::value(Utc::now().fixed_offset()))
                .filter(orders::Column::Id.eq(order.id))
                .filter(orders::Column::PaymentExternalId.is_null())
                .exec(&ctx.db)
                .await?;
        }
        Err(err) => {
            orders::Entity::update_many()
                .col_expr(
                    orders::Column::PaymentPayload,
                    Expr::value(json!({
                        "method": "credit_card",
                        "auto_charge": true,
                        "notice": payment_failure_notice(&err),
                    })),
                )
                .filter(orders::Column::Id.eq(order.id))
                .filter(orders::Column::PaymentExternalId.is_null())
                .exec(&ctx.db)
                .await?;
        }
    }
    Ok(())
}

/// Confirma pagamento via webhook: baixa definitivamente o estoque físico e limpa a reserva.
pub async fn confirm_payment_by_external_id(
    ctx: &AppContext,
    external_id: &str,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    let txn = ctx.db.begin().await?;

    let order = orders::Entity::find()
        .filter(orders::Column::PaymentExternalId.eq(external_id))
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let order_id = order.id;

    // Idempotência: se já foi pago (ou já andou depois de pago), apenas retorna o pedido. Um gateway
    // pode avisar de novo semanas depois, e responder com erro faria ele repetir o aviso para sempre.
    if matches!(order.status.as_str(), "paid" | "processing" | "shipped" | "delivered") {
        txn.commit().await?;
        return get_order_by_id(ctx, order_id).await;
    }

    // The later installments of a card plan are confirmed weeks after the first one, when the order
    // may be canceled or refunded already: they change nothing.
    if order.installments > 1 && order.status != "pending_payment" {
        txn.commit().await?;
        return get_order_by_id(ctx, order_id).await;
    }

    if order.status != "pending_payment" {
        return Err(Error::BadRequest(format!(
            "cannot mark order in status '{}' as paid",
            order.status
        )));
    }

    let mut items = order_items::Entity::find()
        .filter(order_items::Column::OrderId.eq(order_id))
        .all(&txn)
        .await?;
    items.sort_by_key(|i| i.variant_id);

    let now = Utc::now().fixed_offset();
    for item in items {
        if let Some(variant) = product_variants::Entity::find_by_id(item.variant_id)
            .lock_exclusive()
            .one(&txn)
            .await?
        {
            if is_digital_product(&txn, variant.product_id).await? {
                continue;
            }
            let stock_before = variant.stock_quantity;
            let reserved_before = variant.reserved_quantity;
            let new_stock = (stock_before - item.quantity).max(0);
            let new_reserved = (reserved_before - item.quantity).max(0);
            let product_id = variant.product_id;
            let sku = variant.sku.clone();
            let mut active: product_variants::ActiveModel = variant.into();
            active.stock_quantity = Set(new_stock);
            active.reserved_quantity = Set(new_reserved);
            active.updated_at = Set(now);
            let updated_variant = active.update(&txn).await?;

            events::publish(
                &txn,
                DomainEventInput::new(
                    events::STOCK_CHANGED,
                    "product_variant",
                    updated_variant.id,
                    json!({
                        "variant_id": updated_variant.id,
                        "product_id": product_id,
                        "sku": sku,
                        "previous_stock_quantity": stock_before,
                        "stock_quantity": updated_variant.stock_quantity,
                        "previous_reserved_quantity": reserved_before,
                        "reserved_quantity": updated_variant.reserved_quantity,
                        "available_stock": updated_variant.available_stock(),
                        "reason": "order_paid",
                        "order_id": order_id,
                    }),
                ),
            )
            .await?;

            audit::record_stock_change(
                &txn,
                actor,
                StockChangeEntry {
                    variant_id: item.variant_id,
                    product_id,
                    sku: &sku,
                    reason: "payment_confirmed",
                    stock_before,
                    stock_after: new_stock,
                    reserved_before,
                    reserved_after: new_reserved,
                    order_id: Some(order_id),
                },
            )
            .await?;
        }
    }

    let previous_status = order.status.clone();
    let order_number = order.order_number.clone();
    let customer_id = order.customer_id;
    let subtotal_cents = order.subtotal_cents;
    let shipping_cents = order.shipping_cents;
    let discount_cents = order.discount_cents;
    let total_cents = order.total_cents;
    let payment_plugin_id = order.payment_plugin_id.clone();

    let mut active_order: orders::ActiveModel = order.into();
    active_order.status = Set("paid".to_string());
    active_order.reservation_expires_at = Set(None);
    active_order.updated_at = Set(now);
    active_order.update(&txn).await?;

    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_PAID,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "status": "paid",
                "subtotal_cents": subtotal_cents,
                "shipping_cents": shipping_cents,
                "discount_cents": discount_cents,
                "total_cents": total_cents,
                "payment_plugin_id": payment_plugin_id,
                "paid_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;

    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_STATUS_CHANGED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "previous_status": previous_status,
                "status": "paid",
                "total_cents": total_cents,
                "updated_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;

    audit::record(
        &txn,
        actor,
        "order.status_change",
        "order",
        order_id.to_string(),
        json!({
            "order_number": order_number,
            "status": { "before": previous_status, "after": "paid" },
        }),
    )
    .await?;

    txn.commit().await?;
    crate::services::license_keys::assign_for_order(ctx, order_id).await?;
    get_order_by_id(ctx, order_id).await
}

/// Which orders a cancellation may touch, decided with the row locked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CancelScope {
    /// Any status: the store decides.
    Any,
    /// Only an order awaiting payment (automatic expiry, gateway notice).
    PendingOnly,
    /// An order awaiting payment or paid and not yet in preparation: what the customer may cancel.
    PendingOrPaid,
}

/// Cancela um pedido e, se ainda estava aguardando pagamento, libera o estoque reservado. Devolve
/// também o status que o pedido tinha, lido com a linha travada.
pub async fn cancel_order_by_id(
    ctx: &AppContext,
    order_id: Uuid,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    Ok(cancel_order(ctx, order_id, CancelScope::Any, "order_canceled", actor).await?.0)
}

/// The customer cancels their own order: awaiting payment, or paid and not yet in preparation. A
/// paid order goes back to stock and its payment is refunded; from preparation on the customer asks
/// the store instead.
pub async fn cancel_my_order(
    ctx: &AppContext,
    order_id: Uuid,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    let (order, before) =
        cancel_order(ctx, order_id, CancelScope::PendingOrPaid, "order_canceled", actor).await?;
    if before == "paid" {
        after_sales::refund_canceled_order(ctx, order_id, actor).await;
        return get_order_by_id(ctx, order_id).await;
    }
    Ok(order)
}

/// Same as `cancel_order_by_id` for the Admin, with the refund of a paid order when asked.
pub async fn cancel_order_for_admin(
    ctx: &AppContext,
    order_id: Uuid,
    refund: bool,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    let (order, before) =
        cancel_order(ctx, order_id, CancelScope::Any, "order_canceled", actor).await?;
    if refund && before == "paid" {
        after_sales::refund_canceled_order(ctx, order_id, actor).await;
        return get_order_by_id(ctx, order_id).await;
    }
    Ok(order)
}

/// Cancela apenas se o pedido ainda aguarda pagamento (cliente e expiração automática).
/// A checagem roda com a linha travada, então um pagamento confirmado no meio não é desfeito.
pub async fn cancel_pending_order(
    ctx: &AppContext,
    order_id: Uuid,
    reason: &str,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    Ok(cancel_order(ctx, order_id, CancelScope::PendingOnly, reason, actor).await?.0)
}

async fn cancel_order(
    ctx: &AppContext,
    order_id: Uuid,
    scope: CancelScope,
    stock_reason: &str,
    actor: &AuditActor,
) -> Result<(OrderDetail, String)> {
    let txn = ctx.db.begin().await?;

    let order = orders::Entity::find_by_id(order_id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    if order.status == "canceled" {
        txn.commit().await?;
        return Ok((get_order_by_id(ctx, order_id).await?, "canceled".to_string()));
    }

    match scope {
        CancelScope::PendingOnly if order.status != "pending_payment" => {
            return Err(Error::BadRequest(
                "only orders awaiting payment can be canceled".to_string(),
            ))
        }
        CancelScope::PendingOrPaid if !matches!(order.status.as_str(), "pending_payment" | "paid") => {
            return Err(Error::BadRequest(
                "this order is already being prepared: ask the store to cancel it".to_string(),
            ))
        }
        _ => {}
    }

    let should_release_reservation = order.status == "pending_payment";
    // Paid and not yet in preparation: nothing left the warehouse, so the units go back to stock.
    let should_restock = order.status == "paid";
    let previous_status = order.status.clone();
    let order_number = order.order_number.clone();
    let customer_id = order.customer_id;
    let total_cents = order.total_cents;
    let now = Utc::now().fixed_offset();

    if should_release_reservation || should_restock {
        let mut items = order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order_id))
            .all(&txn)
            .await?;
        items.sort_by_key(|i| i.variant_id);

        for item in items {
            if let Some(variant) = product_variants::Entity::find_by_id(item.variant_id)
                .lock_exclusive()
                .one(&txn)
                .await?
            {
                if is_digital_product(&txn, variant.product_id).await? {
                    continue;
                }
                let stock_qty = variant.stock_quantity;
                let reserved_before = variant.reserved_quantity;
                let new_reserved = if should_release_reservation {
                    (reserved_before - item.quantity).max(0)
                } else {
                    reserved_before
                };
                let new_stock = if should_restock {
                    stock_qty.saturating_add(item.quantity)
                } else {
                    stock_qty
                };
                let product_id = variant.product_id;
                let sku = variant.sku.clone();
                let mut active: product_variants::ActiveModel = variant.into();
                active.reserved_quantity = Set(new_reserved);
                active.stock_quantity = Set(new_stock);
                active.updated_at = Set(now);
                let updated_variant = active.update(&txn).await?;

                events::publish(
                    &txn,
                    DomainEventInput::new(
                        events::STOCK_CHANGED,
                        "product_variant",
                        updated_variant.id,
                        json!({
                            "variant_id": updated_variant.id,
                            "product_id": product_id,
                            "sku": sku,
                            "previous_stock_quantity": stock_qty,
                            "stock_quantity": updated_variant.stock_quantity,
                            "previous_reserved_quantity": reserved_before,
                            "reserved_quantity": updated_variant.reserved_quantity,
                            "available_stock": updated_variant.available_stock(),
                            "reason": "order_canceled",
                            "order_id": order_id,
                        }),
                    ),
                )
                .await?;

                audit::record_stock_change(
                    &txn,
                    actor,
                    StockChangeEntry {
                        variant_id: item.variant_id,
                        product_id,
                        sku: &sku,
                        reason: stock_reason,
                        stock_before: stock_qty,
                        stock_after: new_stock,
                        reserved_before,
                        reserved_after: new_reserved,
                        order_id: Some(order_id),
                    },
                )
                .await?;
            }
        }
    }

    let mut active_order: orders::ActiveModel = order.into();
    active_order.status = Set("canceled".to_string());
    active_order.reservation_expires_at = Set(None);
    active_order.updated_at = Set(now);
    active_order.update(&txn).await?;

    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_CANCELED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "previous_status": previous_status,
                "status": "canceled",
                "total_cents": total_cents,
                "canceled_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;

    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_STATUS_CHANGED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "previous_status": previous_status,
                "status": "canceled",
                "total_cents": total_cents,
                "updated_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;

    audit::record(
        &txn,
        actor,
        "order.status_change",
        "order",
        order_id.to_string(),
        json!({
            "order_number": order_number,
            "status": { "before": previous_status, "after": "canceled" },
        }),
    )
    .await?;

    crate::services::license_keys::revoke_for_order(&txn, order_id).await?;

    txn.commit().await?;
    Ok((get_order_by_id(ctx, order_id).await?, previous_status))
}

pub async fn cancel_order_by_external_id(
    ctx: &AppContext,
    external_id: &str,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    let order = orders::Entity::find()
        .filter(orders::Column::PaymentExternalId.eq(external_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    cancel_order_by_id(ctx, order.id, actor).await
}

/// Libera reservas de estoque de pedidos `pending_payment` expirados.
pub async fn release_expired_reservations(ctx: &AppContext) -> Result<u64> {
    let now = Utc::now().fixed_offset();
    let expired = orders::Entity::find()
        .filter(orders::Column::Status.eq("pending_payment"))
        .filter(orders::Column::ReservationExpiresAt.lte(now))
        .all(&ctx.db)
        .await?;

    let system_actor = AuditActor::system("reservation_reaper");
    let mut released = 0u64;
    for order in expired {
        if cancel_pending_order(ctx, order.id, "reservation_expired", &system_actor)
            .await
            .is_ok()
        {
            released += 1;
        }
    }

    Ok(released)
}

pub async fn list_orders(
    ctx: &AppContext,
    customer_id: Option<Uuid>,
    filter: ListOrdersFilter,
) -> Result<PaginatedOrders> {
    let page = filter.page.unwrap_or(1).max(1);
    let per_page = filter.per_page.unwrap_or(20).clamp(1, 100);

    let mut query = orders::Entity::find();

    if let Some(term) = filter.search.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        use sea_orm::ExprTrait;
        let escaped = term
            .to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let mut user_cond = Condition::any()
            .add(Expr::expr(Func::lower(Expr::col(users::Column::Email))).like(pattern.clone()))
            .add(Expr::expr(Func::lower(Expr::col(users::Column::Name))).like(pattern.clone()));
        if customer_id.is_none() {
            user_cond = user_cond.add(
                Expr::expr(Func::lower(Expr::col(users::Column::ExternalId))).like(pattern.clone()),
            );
        }
        let matching_users: Vec<Uuid> = users::Entity::find()
            .filter(user_cond)
            .limit(500)
            .all(&ctx.db)
            .await?
            .into_iter()
            .map(|u| u.id)
            .collect();
        let mut cond = Condition::any().add(
            Expr::expr(Func::lower(Expr::col(orders::Column::OrderNumber))).like(pattern.clone()),
        );
        if customer_id.is_none() {
            cond = cond.add(
                Expr::expr(Func::lower(Expr::col(orders::Column::ExternalId))).like(pattern),
            );
        }
        if !matching_users.is_empty() {
            cond = cond.add(orders::Column::CustomerId.is_in(matching_users));
        }
        query = query.filter(cond);
    }

    let direction = match filter.order.as_deref() {
        Some("asc") => Order::Asc,
        _ => Order::Desc,
    };
    query = match filter.sort.as_deref() {
        Some("order_number") => query.order_by(orders::Column::OrderNumber, direction),
        Some("total_cents") => query
            .order_by(orders::Column::TotalCents, direction)
            .order_by_desc(orders::Column::CreatedAt),
        Some("status") => query
            .order_by(orders::Column::Status, direction)
            .order_by_desc(orders::Column::CreatedAt),
        _ => query.order_by(orders::Column::CreatedAt, direction),
    };

    if let Some(cid) = customer_id {
        query = query.filter(orders::Column::CustomerId.eq(cid));
    }

    if filter.awaiting_reply == Some(true) {
        let ids: Vec<Uuid> = order_messages::Entity::find()
            .filter(order_messages::Column::NeedsReply.eq(true))
            .all(&ctx.db)
            .await?
            .into_iter()
            .map(|m| m.order_id)
            .collect();
        query = query.filter(orders::Column::Id.is_in(ids));
    }

    if let Some(status) = filter.status {
        if !FILTER_STATUSES.contains(&status.as_str()) {
            return Err(Error::BadRequest(format!("invalid order status '{status}'")));
        }
        query = query.filter(orders::Column::Status.eq(status));
    }

    let paginator = query.paginate(&ctx.db, per_page);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = hydrate_orders(&ctx.db, rows).await?;

    Ok(PaginatedOrders {
        items,
        page,
        per_page,
        total,
    })
}

/// Contagem de pedidos por status (para as abas do painel). Inclui a chave `all`.
pub async fn order_status_counts(ctx: &AppContext) -> Result<HashMap<String, u64>> {
    let mut counts = HashMap::new();
    let mut all = 0u64;
    for status in FILTER_STATUSES {
        let n = orders::Entity::find()
            .filter(orders::Column::Status.eq(status))
            .count(&ctx.db)
            .await?;
        all += n;
        counts.insert(status.to_string(), n);
    }
    counts.insert("all".to_string(), all);
    Ok(counts)
}

pub async fn get_order_by_id(ctx: &AppContext, order_id: Uuid) -> Result<OrderDetail> {
    let order = orders::Entity::find_by_id(order_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut hydrated = hydrate_orders(&ctx.db, vec![order]).await?;
    hydrated.pop().ok_or_else(|| Error::NotFound)
}

pub async fn update_order_status(
    ctx: &AppContext,
    order_id: Uuid,
    new_status: String,
    refund: bool,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    if !ALLOWED_ADMIN_STATUSES.contains(&new_status.as_str()) {
        return Err(Error::BadRequest(format!(
            "invalid order status '{new_status}'"
        )));
    }

    if new_status == "canceled" {
        return cancel_order_for_admin(ctx, order_id, refund, actor).await;
    }

    let txn = ctx.db.begin().await?;
    let order = orders::Entity::find_by_id(order_id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    if new_status == "paid" && order.status == "pending_payment" {
        if let Some(ext_id) = order.payment_external_id.clone() {
            drop(txn);
            return confirm_payment_by_external_id(ctx, &ext_id, actor).await;
        }
    }

    let previous_status = order.status.clone();
    let order_number = order.order_number.clone();
    let customer_id = order.customer_id;
    let subtotal_cents = order.subtotal_cents;
    let shipping_cents = order.shipping_cents;
    let discount_cents = order.discount_cents;
    let total_cents = order.total_cents;
    let payment_plugin_id = order.payment_plugin_id.clone();

    if previous_status == new_status {
        txn.commit().await?;
        return get_order_by_id(ctx, order_id).await;
    }

    let now = Utc::now().fixed_offset();
    let mut active: orders::ActiveModel = order.into();
    active.status = Set(new_status.clone());
    active.updated_at = Set(now);
    active.update(&txn).await?;

    audit::record(
        &txn,
        actor,
        "order.status_change",
        "order",
        order_id.to_string(),
        json!({
            "order_number": order_number,
            "status": { "before": previous_status, "after": new_status },
        }),
    )
    .await?;

    if new_status == "paid" {
        events::publish(
            &txn,
            DomainEventInput::new(
                events::ORDER_PAID,
                "order",
                order_id,
                json!({
                    "id": order_id,
                    "order_number": order_number,
                    "customer_id": customer_id,
                    "status": "paid",
                    "subtotal_cents": subtotal_cents,
                    "shipping_cents": shipping_cents,
                    "discount_cents": discount_cents,
                    "total_cents": total_cents,
                    "payment_plugin_id": payment_plugin_id,
                    "paid_at": now.to_rfc3339(),
                }),
            ),
        )
        .await?;
    }

    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_STATUS_CHANGED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "previous_status": previous_status,
                "status": new_status,
                "total_cents": total_cents,
                "updated_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;

    txn.commit().await?;
    if new_status == "paid" {
        crate::services::license_keys::assign_for_order(ctx, order_id).await?;
    }
    get_order_by_id(ctx, order_id).await
}

/// The customer confirms that a shipped order arrived. Only `shipped` moves to `delivered`; an order
/// already delivered stays as it is, so pressing the button twice is harmless. The check runs with
/// the row locked, so an order the store canceled or changed in the meantime is not overwritten.
pub async fn confirm_receipt(
    ctx: &AppContext,
    order_id: Uuid,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    let txn = ctx.db.begin().await?;
    let order = orders::Entity::find_by_id(order_id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    match order.status.as_str() {
        "delivered" => {
            txn.commit().await?;
            return get_order_by_id(ctx, order_id).await;
        }
        "shipped" => {}
        _ => {
            return Err(Error::BadRequest(
                "only a shipped order can be marked as received".to_string(),
            ))
        }
    }

    let order_number = order.order_number.clone();
    let customer_id = order.customer_id;
    let total_cents = order.total_cents;
    let now = Utc::now().fixed_offset();
    let mut active: orders::ActiveModel = order.into();
    active.status = Set("delivered".to_string());
    active.updated_at = Set(now);
    active.update(&txn).await?;

    audit::record(
        &txn,
        actor,
        "order.received",
        "order",
        order_id.to_string(),
        json!({
            "order_number": order_number,
            "status": { "before": "shipped", "after": "delivered" },
        }),
    )
    .await?;
    events::publish(
        &txn,
        DomainEventInput::new(
            events::ORDER_STATUS_CHANGED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": order_number,
                "customer_id": customer_id,
                "previous_status": "shipped",
                "status": "delivered",
                "total_cents": total_cents,
                "updated_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;
    txn.commit().await?;
    get_order_by_id(ctx, order_id).await
}

pub async fn update_order(
    ctx: &AppContext,
    order_id: Uuid,
    input: UpdateOrderInput,
    actor: &AuditActor,
) -> Result<OrderDetail> {
    let order = orders::Entity::find_by_id(order_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before_ext = order.external_id.clone();
    let order_number = order.order_number.clone();
    let mut active: orders::ActiveModel = order.into();

    if let Some(raw_ext) = input.external_id {
        let ext = catalog::normalize_external_id(Some(&raw_ext))?;
        if let Some(ref ext_val) = ext {
            if orders::Entity::find()
                .filter(orders::Column::ExternalId.eq(ext_val))
                .filter(orders::Column::Id.ne(order_id))
                .one(&ctx.db)
                .await?
                .is_some()
            {
                return Err(Error::BadRequest(format!(
                    "order external_id '{ext_val}' already exists"
                )));
            }
        }
        active.external_id = Set(ext);
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    if before_ext != updated.external_id {
        audit::record(
            &ctx.db,
            actor,
            "order.update",
            "order",
            order_id.to_string(),
            json!({
                "order_number": order_number,
                "external_id": { "before": before_ext, "after": updated.external_id },
            }),
        )
        .await?;
    }

    get_order_by_id(ctx, order_id).await
}

pub async fn get_dashboard_stats(ctx: &AppContext) -> Result<DashboardStats> {
    let total_products = products::Entity::find().count(&ctx.db).await?;
    let active_products = products::Entity::find()
        .filter(products::Column::Status.eq("active"))
        .count(&ctx.db)
        .await?;

    let all_orders = orders::Entity::find().all(&ctx.db).await?;
    let total_orders = all_orders.len() as u64;
    let mut pending_payment_orders = 0u64;
    let mut paid_orders = 0u64;
    let mut paid_revenue_cents = 0i64;

    for order in all_orders {
        match order.status.as_str() {
            "pending_payment" => pending_payment_orders += 1,
            "paid" | "processing" | "shipped" | "delivered" => {
                paid_orders += 1;
                paid_revenue_cents += order.total_cents;
            }
            _ => {}
        }
    }

    let physical_ids: HashSet<Uuid> = products::Entity::find()
        .filter(products::Column::ProductType.eq("physical"))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|p| p.id)
        .collect();
    let variants = product_variants::Entity::find().all(&ctx.db).await?;
    let low_stock_variants = variants
        .into_iter()
        .filter(|v| physical_ids.contains(&v.product_id) && v.available_stock() <= 5)
        .count() as u64;

    Ok(DashboardStats {
        total_products,
        active_products,
        total_orders,
        pending_payment_orders,
        paid_orders,
        paid_revenue_cents,
        low_stock_variants,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_payer_is_checked_only_when_the_plugin_asks_for_it() {
        let methods = vec!["pix".to_string(), "boleto".to_string()];
        // Nothing asked: nothing kept.
        let free = check_payer(&[], false, Some("Ana"), Some("123"), Some("pix"), None).unwrap();
        assert!(free.name.is_none() && free.document.is_none() && free.method.is_none());
        // Methods without a choice, or an unknown one, are refused.
        assert!(check_payer(&methods, false, None, None, None, None).is_err());
        assert!(check_payer(&methods, false, None, None, Some("cash"), None).is_err());
        assert_eq!(check_payer(&methods, false, None, None, Some("pix"), None).unwrap().method.as_deref(), Some("pix"));
        // The document is checked and kept as digits; the recipient names the payer when no name is sent.
        let payer = check_payer(&methods, true, None, Some("529.982.247-25"), Some("boleto"), Some("Ana Souza")).unwrap();
        assert_eq!(payer.document.as_deref(), Some("52998224725"));
        assert_eq!(payer.name.as_deref(), Some("Ana Souza"));
        assert!(check_payer(&methods, true, Some("Ana"), Some("529.982.247-24"), Some("pix"), None).is_err());
        assert!(check_payer(&methods, true, None, Some("529.982.247-25"), Some("pix"), None).is_err());
    }
    use crate::plugins::{manager::resolve_origin_zip, traits::ShippingRate};

    fn sample_quotes() -> Vec<PluginShippingQuote> {
        vec![PluginShippingQuote {
            plugin_slug: "carrier-a".to_string(),
            plugin_name: "Carrier A".to_string(),
            rates: vec![
                ShippingRate {
                    service_code: "PAC".to_string(),
                    service_name: "PAC".to_string(),
                    price_cents: 1990,
                    estimated_days: 7,
                },
                ShippingRate {
                    service_code: "SEDEX".to_string(),
                    service_name: "SEDEX".to_string(),
                    price_cents: 3500,
                    estimated_days: 2,
                },
            ],
            message: None,
        }]
    }

    #[test]
    fn client_sent_discount_and_shipping_cents_are_ignored_in_checkout_input() {
        let cart_id = Uuid::new_v4();
        let malicious_payload = json!({
            "cart_id": cart_id,
            "shipping_address": { "zip": "01310-100" },
            "discount_cents": 999_999,
            "shipping_cents": 0,
            "shipping_service_code": "SEDEX",
            "payment_plugin_id": "pix-mock"
        });

        // O payload legado/malicioso é aceito sem erro, mas discount_cents e shipping_cents são descartados.
        let parsed: CheckoutInput = serde_json::from_value(malicious_payload).unwrap();
        assert_eq!(parsed.cart_id, cart_id);
        assert_eq!(parsed.shipping_service_code.as_deref(), Some("SEDEX"));
        assert!(parsed.coupon_code.is_none());

        // Mesmo com o cliente enviando discount_cents=999999 e shipping_cents=0,
        // o total usa apenas o subtotal do catálogo + cotação do servidor (3500) - desconto do cupom (0).
        let subtotal_cents = 10_000;
        let shipping_cents = select_shipping_cents(
            true,
            &sample_quotes(),
            parsed.shipping_service_code.as_deref(),
            parsed.shipping_plugin_slug.as_deref(),
        )
        .unwrap();
        assert_eq!(shipping_cents, 3500);
        let server_discount_cents = 0;
        let total = compute_checkout_total(subtotal_cents, shipping_cents, server_discount_cents);
        assert_eq!(total, 13_500);
    }

    #[test]
    fn no_active_shipping_plugin_defaults_to_zero_and_rejects_unknown_service_code() {
        assert_eq!(select_shipping_cents(false, &[], None, None).unwrap(), 0);
        assert_eq!(select_shipping_cents(false, &[], Some("   "), None).unwrap(), 0);

        let err = select_shipping_cents(false, &[], Some("SEDEX"), None).unwrap_err();
        assert!(matches!(err, Error::BadRequest(_)));
    }

    fn failed_quote(slug: &str) -> PluginShippingQuote {
        PluginShippingQuote {
            plugin_slug: slug.to_string(),
            plugin_name: slug.to_string(),
            rates: vec![],
            message: Some(plugins::manager::SHIPPING_UNAVAILABLE_MESSAGE.to_string()),
        }
    }

    fn assert_shipping_unavailable(err: Error) {
        let Error::CustomError(status, detail) = err else {
            panic!("expected a CustomError");
        };
        assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
        let body = format!("{detail:?}");
        assert!(body.contains("shipping_unavailable"));
        assert!(!body.contains("wasm"));
    }

    #[test]
    fn failing_shipping_plugin_gives_the_generic_503() {
        let all_failed = vec![failed_quote("carrier-a")];
        assert_shipping_unavailable(
            select_shipping_cents(true, &all_failed, Some("PAC"), None).unwrap_err(),
        );
        assert_shipping_unavailable(
            select_shipping_cents(true, &all_failed, None, None).unwrap_err(),
        );

        // Another plugin works: its rate is used and the failing one is ignored.
        let mut mixed = vec![failed_quote("broken")];
        mixed.extend(sample_quotes());
        assert_eq!(select_shipping_cents(true, &mixed, Some("PAC"), None).unwrap(), 1990);
        // The shopper picked the broken plugin's service: generic error, not "unknown code".
        assert_shipping_unavailable(
            select_shipping_cents(true, &mixed, Some("X"), Some("broken")).unwrap_err(),
        );
        // An unknown code with only healthy quotes stays a 400.
        assert!(matches!(
            select_shipping_cents(true, &sample_quotes(), Some("X"), None).unwrap_err(),
            Error::BadRequest(_)
        ));
    }

    #[test]
    fn active_shipping_plugin_requires_known_service_code() {
        let quotes = sample_quotes();

        assert_eq!(
            select_shipping_cents(true, &quotes, Some("PAC"), None).unwrap(),
            1990
        );
        assert_eq!(
            select_shipping_cents(true, &quotes, Some("SEDEX"), Some("carrier-a")).unwrap(),
            3500
        );

        let missing = select_shipping_cents(true, &quotes, None, None).unwrap_err();
        assert!(matches!(missing, Error::BadRequest(_)));

        let unknown = select_shipping_cents(true, &quotes, Some("FREE_HACK"), None).unwrap_err();
        assert!(matches!(unknown, Error::BadRequest(_)));

        let wrong_plugin =
            select_shipping_cents(true, &quotes, Some("SEDEX"), Some("other-carrier")).unwrap_err();
        assert!(matches!(wrong_plugin, Error::BadRequest(_)));
    }

    #[test]
    fn coupon_discount_applies_only_from_server_evaluation() {
        let now = Utc::now().fixed_offset();
        let coupon = discounts_model::Model {
            id: Uuid::new_v4(),
            code: "SAVE10".to_string(),
            name: "10% off".to_string(),
            discount_type: "percentage".to_string(),
            value: 10,
            min_order_cents: 0,
            max_uses: None,
            uses_count: 0,
            starts_at: None,
            ends_at: None,
            is_active: true,
            first_order_only: false,
            max_uses_per_customer: None,
            created_at: now,
            updated_at: now,
        };

        let subtotal = 20_000;
        let shipping = select_shipping_cents(true, &sample_quotes(), Some("PAC"), None).unwrap();
        let discount = discounts::evaluate_discount(&coupon, subtotal, shipping).unwrap();
        assert_eq!(discount, 2_000);
        assert_eq!(compute_checkout_total(subtotal, shipping, discount), 19_990);

        // Cupom de frete grátis desconta o frete calculado no servidor
        let free_ship = discounts_model::Model {
            discount_type: "free_shipping".to_string(),
            value: 0,
            ..coupon
        };
        let free_ship_discount =
            discounts::evaluate_discount(&free_ship, subtotal, shipping).unwrap();
        assert_eq!(free_ship_discount, 1990);
        assert_eq!(
            compute_checkout_total(subtotal, shipping, free_ship_discount),
            20_000
        );
    }

    #[test]
    fn origin_zip_prefers_store_setting_over_client_input() {
        assert_eq!(
            resolve_origin_zip(Some("01310-100"), Some("99999-999")),
            Some("01310-100".to_string())
        );
        assert_eq!(
            resolve_origin_zip(Some("  "), Some("04538-132")),
            Some("04538-132".to_string())
        );
        assert_eq!(
            resolve_origin_zip(None, Some("04538-132")),
            Some("04538-132".to_string())
        );
        assert_eq!(resolve_origin_zip(None, None), None);
    }

    #[test]
    fn extract_dest_zip_supports_common_address_keys() {
        assert_eq!(
            extract_dest_zip(&json!({ "zip": "01310-100" })),
            Some("01310-100".to_string())
        );
        assert_eq!(
            extract_dest_zip(&json!({ "postal_code": "10001" })),
            Some("10001".to_string())
        );
        assert_eq!(extract_dest_zip(&json!({ "zip": "   " })), None);
    }

    fn tiered() -> installments::InstallmentPolicy {
        installments::InstallmentPolicy {
            rules: vec![installments::InstallmentRule { from: 2, to: 6, fee_percent: 5.0 }],
            min_installment_cents: 500,
            min_order_cents: 0,
        }
    }

    #[test]
    fn the_server_refuses_a_number_of_installments_that_is_not_an_option() {
        assert!(installment_choice(&tiered(), Some("credit_card"), Some(7), 100_000, true).is_err());
        assert!(installment_choice(&tiered(), Some("credit_card"), Some(0), 100_000, true).is_err());
        let ok = installment_choice(&tiered(), Some("credit_card"), Some(4), 100_000, true).unwrap();
        assert_eq!((ok.fee_cents, ok.total_cents), (5_000, 105_000));
        // no number means in full
        let full = installment_choice(&tiered(), Some("credit_card"), None, 100_000, true).unwrap();
        assert_eq!((full.installments, full.fee_cents, full.total_cents), (1, 0, 100_000));
    }

    #[test]
    fn a_plugin_that_cannot_split_refuses_installments_and_stores_no_fee() {
        // no plugin, plugin off or plugin without the flag all arrive here as `supported = false`
        let err = installment_choice(&tiered(), Some("credit_card"), Some(4), 100_000, false);
        assert!(matches!(err, Err(Error::BadRequest(_))));
        // 1x, with or without the number, is always fine and carries no fee
        for requested in [None, Some(1)] {
            let o = installment_choice(&tiered(), Some("credit_card"), requested, 100_000, false).unwrap();
            assert_eq!((o.installments, o.fee_cents, o.total_cents), (1, 0, 100_000));
        }
        // pix never asks for installments, so the number is ignored rather than refused
        assert!(installment_choice(&tiered(), Some("pix"), Some(4), 100_000, false).is_ok());
    }

    #[test]
    fn installments_are_ignored_for_pix_and_boleto() {
        for method in [Some("pix"), Some("boleto"), None] {
            let o = installment_choice(&tiered(), method, Some(6), 100_000, true).unwrap();
            assert_eq!((o.installments, o.fee_cents, o.total_cents), (1, 0, 100_000));
        }
    }

    fn card(number: &str) -> CardData {
        CardData {
            holder_name: " Ana Souza ".into(),
            number: number.into(),
            expiry_month: "7".into(),
            expiry_year: "29".into(),
            cvv: "123".into(),
            billing_zip: None,
            billing_number: None,
            billing_phone: None,
        }
    }

    #[test]
    fn a_card_is_taken_only_where_the_plugin_shows_its_form() {
        // No form: a card is refused, so the number never reaches a plugin that did not ask for it.
        assert!(check_card(false, Some("credit_card"), Some(card("4111 1111 1111 1111"))).is_err());
        assert!(check_card(true, Some("pix"), Some(card("4111111111111111"))).is_err());
        assert!(check_card(false, Some("credit_card"), None).unwrap().is_none());
        // With the form on, the card is required.
        assert!(check_card(true, Some("credit_card"), None).is_err());
        let ok = check_card(true, Some("credit_card"), Some(card("4111 1111 1111 1111")))
            .unwrap()
            .unwrap();
        assert_eq!(ok.number, "4111111111111111");
        assert_eq!(ok.expiry_month, "07");
        assert_eq!(ok.expiry_year, "2029");
        assert_eq!(ok.holder_name, "Ana Souza");
    }

    #[test]
    fn a_bad_card_is_refused_before_the_gateway_sees_it() {
        for number in ["4111111111111112", "1234", "abcd efgh ijkl mnop"] {
            assert!(check_card(true, Some("credit_card"), Some(card(number))).is_err(), "{number}");
        }
        let mut c = card("4111111111111111");
        c.expiry_month = "13".into();
        assert!(check_card(true, Some("credit_card"), Some(c)).is_err());
        let mut c = card("4111111111111111");
        c.cvv = "12".into();
        assert!(check_card(true, Some("credit_card"), Some(c)).is_err());
    }

    #[test]
    fn the_card_never_shows_in_debug_output() {
        let text = format!("{:?}", card("4111111111111111"));
        assert!(!text.contains("4111") && !text.contains("123"));
    }

    #[test]
    fn the_card_holders_address_wins_over_the_delivery_address() {
        let shipping = json!({ "zip": "01310-100", "number": "10", "phone": "11999990000" });
        let plain = check_card(true, Some("credit_card"), Some(card("4111111111111111"))).unwrap().unwrap();
        let from_delivery = payer_address(&shipping, &plain);
        assert_eq!(from_delivery.zip.as_deref(), Some("01310-100"));
        assert_eq!(from_delivery.number.as_deref(), Some("10"));

        let mut typed = card("4111111111111111");
        typed.billing_zip = Some("20040-020".into());
        typed.billing_number = Some(" 500 ".into());
        let typed = check_card(true, Some("credit_card"), Some(typed)).unwrap().unwrap();
        let address = payer_address(&json!({ "recipient_name": "Ana" }), &typed);
        assert_eq!(address.zip.as_deref(), Some("20040020"));
        assert_eq!(address.number.as_deref(), Some("500"));

        let mut bad = card("4111111111111111");
        bad.billing_zip = Some("123".into());
        assert!(check_card(true, Some("credit_card"), Some(bad)).is_err());
    }

    #[test]
    fn a_gateway_token_is_taken_only_where_its_fields_are_shown() {
        let card = |token: &str| Some(GatewayCard { token: token.to_string(), brand: "master".to_string() });
        assert!(check_gateway_card(true, Some("credit_card"), card("abc123")).unwrap().is_some());
        assert!(check_gateway_card(true, Some("credit_card"), None).is_err());
        assert!(check_gateway_card(false, Some("credit_card"), card("abc123")).is_err());
        assert!(check_gateway_card(true, Some("pix"), card("abc123")).is_err());
        assert!(check_gateway_card(true, Some("credit_card"), card("a b")).is_err());
        assert!(check_gateway_card(false, Some("pix"), None).unwrap().is_none());
    }
}
