//! Queues the e-mails customers get about their orders, from the domain events.

use std::collections::HashMap;

use async_trait::async_trait;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder};
use uuid::Uuid;

use crate::{
    models::{
        domain_events, order_items, orders, product_images, product_variants, products, shipments,
        users,
    },
    services::{
        downloads, email_render,
        email_texts::{self, Language},
        events::{self, EventSubscriber},
        invoices, mail, seo, store_settings,
    },
};

pub struct OrderEmailSubscriber {
    pub ctx: AppContext,
}

/// What a message talks about. Payment and cancellation have their own events, so a status change
/// only matters from preparation on.
fn subject_status(event: &domain_events::Model) -> Option<&str> {
    match event.event_type.as_str() {
        // A renewal has its own notice, sent by the subscriptions.
        events::ORDER_CREATED => (event.payload["renewal"] != true).then_some("pending_payment"),
        events::ORDER_PAID => Some("paid"),
        events::ORDER_CANCELED => Some("canceled"),
        events::ORDER_STATUS_CHANGED => event
            .payload
            .get("status")
            .and_then(|v| v.as_str())
            .filter(|s| matches!(*s, "processing" | "shipped" | "delivered" | "returned")),
        // Only money that actually went back; a pending or failed refund says nothing.
        events::REFUND_UPDATED => {
            (event.payload.get("status").and_then(|v| v.as_str()) == Some("completed"))
                .then_some("refunded")
        }
        events::INVOICE_UPDATED => {
            (event.payload["became_authorized"] == true).then_some("invoiced")
        }
        _ => None,
    }
}

/// The order's products as the message shows them, and whether all of them are digital.
async fn order_lines(
    txn: &DatabaseTransaction,
    order_id: Uuid,
    base: &str,
    language: Language,
    currency: &str,
) -> Result<(Vec<mail::Item>, bool)> {
    let lines = order_items::Entity::find()
        .filter(order_items::Column::OrderId.eq(order_id))
        .order_by_asc(order_items::Column::CreatedAt)
        .all(txn)
        .await?;
    let variants: HashMap<Uuid, product_variants::Model> = product_variants::Entity::find()
        .filter(product_variants::Column::Id.is_in(lines.iter().map(|l| l.variant_id)))
        .all(txn)
        .await?
        .into_iter()
        .map(|v| (v.id, v))
        .collect();
    let product_ids: Vec<Uuid> = variants.values().map(|v| v.product_id).collect();
    let digital: Vec<Uuid> = products::Entity::find()
        .filter(products::Column::Id.is_in(product_ids.clone()))
        .filter(products::Column::ProductType.eq("digital"))
        .all(txn)
        .await?
        .into_iter()
        .map(|p| p.id)
        .collect();
    let mut images: HashMap<Uuid, String> = HashMap::new();
    for image in product_images::Entity::find()
        .filter(product_images::Column::ProductId.is_in(product_ids))
        .order_by_asc(product_images::Column::Position)
        .all(txn)
        .await?
    {
        images.entry(image.product_id).or_insert(image.url);
    }
    let all_digital = !lines.is_empty()
        && lines
            .iter()
            .all(|l| variants.get(&l.variant_id).is_some_and(|v| digital.contains(&v.product_id)));
    let items = lines
        .into_iter()
        .map(|line| {
            let image = variants.get(&line.variant_id).and_then(|v| {
                v.image_url
                    .clone()
                    .filter(|u| !u.trim().is_empty())
                    .or_else(|| images.get(&v.product_id).cloned())
            });
            mail::Item {
                price: email_texts::format_amount(
                    language,
                    currency,
                    line.unit_price_cents * i64::from(line.quantity),
                ),
                name: line.title_snapshot,
                quantity: line.quantity,
                image: image.map(|url| email_render::absolute(base, url)),
            }
        })
        .collect();
    Ok((items, all_digital))
}

#[async_trait]
impl EventSubscriber for OrderEmailSubscriber {
    fn kind(&self) -> &'static str {
        "order_emails"
    }

    async fn on_event(
        &self,
        txn: &DatabaseTransaction,
        event: &domain_events::Model,
    ) -> Result<u64> {
        let Some(status) = subject_status(event) else {
            return Ok(0);
        };
        if !mail::is_configured(&self.ctx).await? {
            return Ok(0);
        }
        if mail::load_settings(txn)
            .await?
            .is_some_and(|s| !s.order_emails)
        {
            return Ok(0);
        }
        // A refund event is about the refund; the order comes in its payload.
        let order_id = if status == "refunded" {
            event.payload["order_id"].as_str().and_then(|v| Uuid::parse_str(v).ok())
        } else {
            Some(event.entity_id)
        };
        let Some(order_id) = order_id else {
            return Ok(0);
        };
        let Some(order) = orders::Entity::find_by_id(order_id).one(txn).await? else {
            return Ok(0);
        };
        let account = match order.customer_id {
            Some(id) => users::Entity::find_by_id(id).one(txn).await?,
            None => None,
        };
        let Some(to) = account
            .map(|user| user.email)
            .or_else(|| order.customer_email.clone())
            .filter(|email| email.contains('@'))
        else {
            return Ok(0);
        };

        let store = store_settings::get_settings(&self.ctx).await?;
        let language = Language::from_locale(&store.default_locale);
        let currency = &store.default_currency;
        let base = seo::public_url(&self.ctx);
        let (items, digital) = order_lines(txn, order.id, &base, language, currency).await?;
        let address = if digital {
            String::new()
        } else {
            email_texts::address_text(language, &order.shipping_address)
        };
        let mut vars = vec![
            ("order", order.order_number.clone()),
            ("total", email_texts::format_amount(language, currency, order.total_cents)),
            (
                "totals",
                email_texts::totals_text(
                    language,
                    currency,
                    order.subtotal_cents,
                    order.shipping_cents,
                    order.discount_cents,
                    order.installment_fee_cents,
                    order.total_cents,
                ),
            ),
            ("address", address),
            ("payment_method", email_texts::payment_text(language, order.payment_method.as_deref())),
            ("order_link", format!("{base}/orders/{}", order.id)),
        ];
        if status == "refunded" {
            let amount = event.payload["amount_cents"].as_i64().unwrap_or_default();
            vars = vec![
                ("order", order.order_number.clone()),
                ("total", email_texts::format_amount(language, currency, order.total_cents)),
                ("refund", email_texts::format_amount(language, currency, amount)),
                ("order_link", format!("{base}/orders/{}", order.id)),
            ];
        }
        // Links and number as they are now: a later change may have canceled the invoice.
        let invoice = match status {
            "invoiced" => match invoices::of_order(txn, order.id).await? {
                Some(invoice) if invoice.status == "authorized" && order.status != "canceled" => {
                    Some(invoice)
                }
                _ => return Ok(0),
            },
            _ => None,
        };
        let Some(mut email) =
            email_texts::order_update(language, &store.store_name, &to, status, vars, items)
        else {
            return Ok(0);
        };
        if status == "shipped" {
            let sent = shipments::Entity::find()
                .filter(shipments::Column::OrderId.eq(order.id))
                .order_by_desc(shipments::Column::CreatedAt)
                .one(txn)
                .await?;
            if let Some(sent) = sent {
                let tracking: Vec<String> = [
                    Some(sent.carrier),
                    sent.tracking_code,
                    sent.tracking_url,
                ]
                .into_iter()
                .flatten()
                .collect();
                email = email_texts::with_extra(email, tracking.join("\n"));
            }
        }
        if let Some(invoice) = invoice {
            email = email_texts::with_extra(email, email_texts::invoice_text(language, &invoice));
        }
        if status == "paid" {
            let dl_block = match downloads::list_for_order(&self.ctx, order.id).await {
                Ok(list) => downloads::email_block(&list, language),
                Err(_) => None,
            };
            let key_block = match crate::services::license_keys::list_for_order(&self.ctx.db, order.id).await {
                Ok(keys) => crate::services::license_keys::email_block(&keys, language),
                Err(_) => None,
            };
            let extra = [dl_block, key_block]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n\n");
            if !extra.is_empty() {
                email = email_texts::with_extra(email, extra);
            }
        }
        mail::enqueue(txn, email).await?;
        Ok(1)
    }
}
