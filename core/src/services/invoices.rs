//! The invoice (NF-e) of an order. The core never issues one: an ERP does, through a plugin or by
//! hand, and the store keeps the number, the key and the links to show them to the customer.

use std::collections::HashMap;

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::{order_invoices, order_items, orders, product_variants, products, users},
    services::{
        audit::{self, AuditActor},
        events::{self, DomainEventInput},
        store_settings,
    },
};

pub const STATUSES: [&str; 4] = ["pending", "authorized", "rejected", "canceled"];
const MAX_URL_CHARS: usize = 2000;
/// Address keys an invoice may use. Anything else a theme stored stays in the store.
const ADDRESS_KEYS: [&str; 10] = [
    "recipient_name",
    "phone",
    "street",
    "number",
    "complement",
    "neighborhood",
    "city",
    "state",
    "zip",
    "country",
];

/// What is recorded. A field left out keeps the saved value, and an empty text clears it, unless
/// the number or the access key change: that is another invoice and starts blank.
#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct InvoiceInput {
    /// `pending`, `authorized`, `rejected` or `canceled`.
    pub status: String,
    pub number: Option<String>,
    pub series: Option<String>,
    /// 44 characters. Spaces are ignored.
    pub access_key: Option<String>,
    /// `https://` address of the DANFE PDF.
    pub danfe_url: Option<String>,
    /// `https://` address of the XML.
    pub xml_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InvoiceView {
    pub status: String,
    pub number: Option<String>,
    pub series: Option<String>,
    pub access_key: Option<String>,
    pub danfe_url: Option<String>,
    pub xml_url: Option<String>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

impl From<order_invoices::Model> for InvoiceView {
    fn from(m: order_invoices::Model) -> Self {
        Self {
            status: m.status,
            number: m.number,
            series: m.series,
            access_key: m.access_key,
            danfe_url: m.danfe_url,
            xml_url: m.xml_url,
            updated_at: m.updated_at,
        }
    }
}

impl InvoiceView {
    /// The customer sees an invoice only once it exists for the tax authority.
    pub fn visible_to_customer(&self) -> bool {
        matches!(self.status.as_str(), "authorized" | "canceled")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Fields {
    status: String,
    number: Option<String>,
    series: Option<String>,
    access_key: Option<String>,
    danfe_url: Option<String>,
    xml_url: Option<String>,
}

fn bad<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::BadRequest(message.into()))
}

/// `None` when left out, `Some(None)` to clear.
fn digits(field: &str, raw: Option<&str>, max: usize) -> Result<Option<Option<String>>> {
    let Some(raw) = raw.map(str::trim) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(Some(None));
    }
    if raw.len() > max || !raw.chars().all(|c| c.is_ascii_digit()) {
        return bad(format!("{field} must have up to {max} digits"));
    }
    Ok(Some(Some(raw.to_string())))
}

fn access_key(raw: Option<&str>) -> Result<Option<Option<String>>> {
    let Some(raw) = raw else { return Ok(None) };
    let key: String = raw.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    if key.is_empty() {
        return Ok(Some(None));
    }
    // Letters are valid: the alphanumeric CNPJ is part of the key. Model and number stay digits.
    if key.len() != 44 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return bad("access_key must have 44 letters or digits");
    }
    Ok(Some(Some(key)))
}

fn https_url(field: &str, raw: Option<&str>) -> Result<Option<Option<String>>> {
    let Some(raw) = raw.map(str::trim) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(Some(None));
    }
    let clean = raw.len() <= MAX_URL_CHARS
        && !raw.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'<>\\`".contains(c));
    let parsed = clean.then(|| url::Url::parse(raw).ok()).flatten();
    let ok = parsed.is_some_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    });
    if !ok {
        return bad(format!("{field} must be an https:// address"));
    }
    Ok(Some(Some(raw.to_string())))
}

/// The saved invoice after `input`, or why it is refused.
fn merge(current: Option<&Fields>, input: &InvoiceInput) -> Result<Fields> {
    let status = input.status.trim().to_ascii_lowercase();
    if !STATUSES.contains(&status.as_str()) {
        return bad(format!("status must be one of: {}", STATUSES.join(", ")));
    }
    let number = digits("number", input.number.as_deref(), 9)?;
    let series = digits("series", input.series.as_deref(), 3)?;
    let key = access_key(input.access_key.as_deref())?;
    let danfe_url = https_url("danfe_url", input.danfe_url.as_deref())?;
    let xml_url = https_url("xml_url", input.xml_url.as_deref())?;

    let differs = |new: &Option<Option<String>>, old: &Option<String>| {
        matches!((new, old), (Some(Some(new)), Some(old)) if new != old)
    };
    let other_invoice = current
        .is_some_and(|c| differs(&number, &c.number) || differs(&key, &c.access_key));
    let base = current.filter(|_| !other_invoice);

    if let Some(saved) = base {
        // Notices can arrive out of order: an issued or canceled invoice never goes back.
        let back = match saved.status.as_str() {
            "authorized" => matches!(status.as_str(), "pending" | "rejected"),
            "canceled" => status != "canceled",
            _ => false,
        };
        if back {
            return bad(format!(
                "this invoice is already {}; it cannot become {status}",
                saved.status
            ));
        }
    }
    let keep = |new: Option<Option<String>>, old: fn(&Fields) -> &Option<String>| {
        new.unwrap_or_else(|| base.and_then(|b| old(b).clone()))
    };
    let next = Fields {
        number: keep(number, |f| &f.number),
        series: keep(series, |f| &f.series),
        access_key: keep(key, |f| &f.access_key),
        danfe_url: keep(danfe_url, |f| &f.danfe_url),
        xml_url: keep(xml_url, |f| &f.xml_url),
        status,
    };
    if next.status == "authorized" && (next.number.is_none() || next.access_key.is_none()) {
        return bad("an authorized invoice needs number and access_key");
    }
    Ok(next)
}

/// Records the invoice of an order. The same data twice changes nothing.
pub async fn record(
    ctx: &AppContext,
    order_id: Uuid,
    input: InvoiceInput,
    actor: &AuditActor,
) -> Result<InvoiceView> {
    let txn = ctx.db.begin().await?;
    let order = orders::Entity::find_by_id(order_id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if order.status == "pending_payment" {
        return bad("an order awaiting payment has no invoice");
    }
    let saved = order_invoices::Entity::find_by_id(order_id).one(&txn).await?;
    let current = saved.as_ref().map(|m| Fields {
        status: m.status.clone(),
        number: m.number.clone(),
        series: m.series.clone(),
        access_key: m.access_key.clone(),
        danfe_url: m.danfe_url.clone(),
        xml_url: m.xml_url.clone(),
    });
    let mut next = merge(current.as_ref(), &input)?;
    // The links open documents with the customer's data: none for a deleted account.
    if let Some(customer_id) = order.customer_id {
        let user = users::Entity::find_by_id(customer_id).one(&txn).await?;
        if user.is_some_and(|u| crate::services::privacy::is_deleted_email(&u.email)) {
            next.danfe_url = None;
            next.xml_url = None;
        }
    }
    if current.as_ref() == Some(&next) {
        if let Some(model) = saved {
            txn.commit().await?;
            return Ok(model.into());
        }
    }

    let now = Utc::now().fixed_offset();
    let became_authorized = next.status == "authorized"
        && current
            .as_ref()
            .is_none_or(|c| c.status != "authorized" || c.access_key != next.access_key);
    let model = order_invoices::ActiveModel {
        order_id: Set(order_id),
        status: Set(next.status.clone()),
        number: Set(next.number.clone()),
        series: Set(next.series.clone()),
        access_key: Set(next.access_key.clone()),
        danfe_url: Set(next.danfe_url.clone()),
        xml_url: Set(next.xml_url.clone()),
        created_at: Set(saved.as_ref().map_or(now, |m| m.created_at)),
        updated_at: Set(now),
    };
    let model = if saved.is_some() {
        model.update(&txn).await?
    } else {
        model.insert(&txn).await?
    };
    events::publish(
        &txn,
        DomainEventInput::new(
            events::INVOICE_UPDATED,
            "invoice",
            order_id,
            json!({
                "order_id": order_id,
                "order_number": order.order_number,
                "status": next.status,
                "number": next.number,
                "series": next.series,
                "became_authorized": became_authorized,
            }),
        ),
    )
    .await?;
    audit::record(
        &txn,
        actor,
        "invoice.record",
        "order",
        order_id.to_string(),
        json!({
            "status": next.status,
            "number": next.number,
            "series": next.series,
            // Not `access_key`: the audit log hides fields with that name.
            "nfe_key": next.access_key,
            "has_danfe": next.danfe_url.is_some(),
            "has_xml": next.xml_url.is_some(),
        }),
    )
    .await?;
    txn.commit().await?;
    Ok(model.into())
}

pub async fn of_order<C: ConnectionTrait>(db: &C, order_id: Uuid) -> Result<Option<InvoiceView>> {
    Ok(order_invoices::Entity::find_by_id(order_id)
        .one(db)
        .await?
        .map(Into::into))
}

pub async fn of_orders<C: ConnectionTrait>(
    db: &C,
    order_ids: &[Uuid],
) -> Result<HashMap<Uuid, InvoiceView>> {
    Ok(order_invoices::Entity::find()
        .filter(order_invoices::Column::OrderId.is_in(order_ids.iter().copied()))
        .all(db)
        .await?
        .into_iter()
        .map(|m| (m.order_id, m.into()))
        .collect())
}

/// Removes the links of a deleted account's invoices. Number and key stay: they are tax records.
pub async fn erase_links<C: ConnectionTrait>(db: &C, order_ids: &[Uuid]) -> Result<()> {
    order_invoices::Entity::update_many()
        .col_expr(order_invoices::Column::DanfeUrl, sea_orm::sea_query::Expr::value(None::<String>))
        .col_expr(order_invoices::Column::XmlUrl, sea_orm::sea_query::Expr::value(None::<String>))
        .filter(order_invoices::Column::OrderId.is_in(order_ids.iter().copied()))
        .exec(db)
        .await?;
    Ok(())
}

/// What an ERP needs to issue the invoice of an order, for plugins the owner gave `invoice_data`.
/// It carries the customer's CPF or CNPJ, so it is built field by field.
pub async fn order_data(ctx: &AppContext, order_id: Uuid) -> Result<Option<Value>> {
    let Some(order) = orders::Entity::find_by_id(order_id).one(&ctx.db).await? else {
        return Ok(None);
    };
    let items = order_items::Entity::find()
        .filter(order_items::Column::OrderId.eq(order_id))
        .all(&ctx.db)
        .await?;
    let variants: HashMap<Uuid, product_variants::Model> = product_variants::Entity::find()
        .filter(product_variants::Column::Id.is_in(items.iter().map(|i| i.variant_id)))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|v| (v.id, v))
        .collect();
    let catalog: HashMap<Uuid, products::Model> = products::Entity::find()
        .filter(products::Column::Id.is_in(variants.values().map(|v| v.product_id)))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let account = match order.customer_id {
        Some(id) => users::Entity::find_by_id(id)
            .one(&ctx.db)
            .await?
            .filter(|u| !crate::services::privacy::is_deleted_email(&u.email)),
        None => None,
    };
    let address: serde_json::Map<String, Value> = ADDRESS_KEYS
        .iter()
        .filter_map(|key| {
            order
                .shipping_address
                .get(*key)
                .map(|value| ((*key).to_string(), value.clone()))
        })
        .collect();
    let name = order
        .customer_name
        .clone()
        .or_else(|| account.as_ref().map(|u| u.name.clone()))
        .or_else(|| address.get("recipient_name").and_then(Value::as_str).map(String::from));
    let email = account
        .map(|u| u.email)
        .or_else(|| order.customer_email.clone());
    let lines: Vec<Value> = items
        .iter()
        .map(|item| {
            let variant = variants.get(&item.variant_id);
            let product = variant.and_then(|v| catalog.get(&v.product_id));
            json!({
                "sku": item.sku_snapshot,
                "title": item.title_snapshot,
                "quantity": item.quantity,
                "unit_price_cents": item.unit_price_cents,
                "ncm": product.and_then(|p| p.ncm.clone()),
                "gtin": variant.and_then(|v| v.gtin.clone()),
                "digital": product.is_some_and(|p| p.product_type == "digital"),
            })
        })
        .collect();
    Ok(Some(json!({
        "order_id": order.id,
        "order_number": order.order_number,
        "status": order.status,
        "created_at": order.created_at.to_rfc3339(),
        "currency": store_settings::get_settings(ctx).await?.default_currency,
        "customer": { "name": name, "email": email, "document": order.customer_document },
        "shipping_address": address,
        "payment_method": order.payment_method,
        "installments": order.installments,
        "installment_fee_cents": order.installment_fee_cents,
        "subtotal_cents": order.subtotal_cents,
        "shipping_cents": order.shipping_cents,
        "discount_cents": order.discount_cents,
        "total_cents": order.total_cents,
        "items": lines,
        "invoice": of_order(&ctx.db, order_id).await?,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "35260111222333000181550010000000421000000427";

    fn input(status: &str) -> InvoiceInput {
        InvoiceInput { status: status.into(), ..Default::default() }
    }

    fn authorized() -> InvoiceInput {
        InvoiceInput {
            number: Some("42".into()),
            series: Some("1".into()),
            access_key: Some(KEY.into()),
            danfe_url: Some("https://erp.example.com/danfe/42.pdf".into()),
            ..input("authorized")
        }
    }

    #[test]
    fn authorized_needs_number_and_key() {
        assert!(merge(None, &input("authorized")).is_err());
        assert!(merge(None, &authorized()).is_ok());
        assert!(merge(None, &input("pending")).is_ok());
        assert!(merge(None, &input("issued")).is_err());
    }

    #[test]
    fn only_https_links_without_credentials() {
        for bad in [
            "http://erp.example.com/a.pdf",
            "javascript:alert(1)",
            "https://user:pass@erp.example.com/a.pdf",
            "https://erp.example.com/a b.pdf",
            "https://erp.example.com/\"x",
            "//erp.example.com/a.pdf",
        ] {
            let sent = InvoiceInput { danfe_url: Some(bad.into()), ..input("pending") };
            assert!(merge(None, &sent).is_err(), "{bad}");
        }
    }

    #[test]
    fn number_series_and_key_are_checked() {
        let spaced = InvoiceInput {
            access_key: Some(KEY.chars().collect::<Vec<_>>().chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")),
            ..authorized()
        };
        assert_eq!(merge(None, &spaced).unwrap().access_key.as_deref(), Some(KEY));
        assert!(merge(None, &InvoiceInput { access_key: Some("123".into()), ..authorized() }).is_err());
        assert!(merge(None, &InvoiceInput { number: Some("4a".into()), ..authorized() }).is_err());
        assert!(merge(None, &InvoiceInput { series: Some("1000".into()), ..authorized() }).is_err());
    }

    #[test]
    fn repeating_keeps_everything_and_old_notices_are_refused() {
        let saved = merge(None, &authorized()).unwrap();
        assert_eq!(merge(Some(&saved), &authorized()).unwrap(), saved);
        assert_eq!(merge(Some(&saved), &input("authorized")).unwrap(), saved);
        assert!(merge(Some(&saved), &input("pending")).is_err());
        let canceled = merge(Some(&saved), &input("canceled")).unwrap();
        assert_eq!(canceled.access_key, saved.access_key);
        assert!(merge(Some(&canceled), &authorized()).is_err());
    }

    #[test]
    fn another_number_is_another_invoice() {
        let canceled = merge(Some(&merge(None, &authorized()).unwrap()), &input("canceled")).unwrap();
        let next = InvoiceInput { number: Some("43".into()), ..input("pending") };
        let fields = merge(Some(&canceled), &next).unwrap();
        assert_eq!(fields.status, "pending");
        assert_eq!(fields.access_key, None);
        assert_eq!(fields.danfe_url, None);
    }
}
