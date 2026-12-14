//! Fake payment gateway for the development harness. No network, no real money.
//!
//! - `create_payment` answers like a gateway: a payment URL for `pix`, `boleto` and `credit_card`.
//!   It fails (a decline) when the customer e-mail contains the configured `decline_trigger`.
//! - `handle_webhook` turns `{"external_id", "status"}` into an action, so a scenario can "pay"
//!   an order by posting to `/api/v1/webhooks/plugins/harness-payment`.
//!
//! Installments: the same code is packaged twice. `manifest.json` (slug `harness-payment`) does not
//! declare `supports_installments`; `manifest.installments.json` (slug `harness-payment-installments`)
//! does. The plugin echoes `order.installments` and `order.installment_fee_cents` back in the
//! payload (`installments`, `installment_fee_cents`, `installments_received`, `document_received`), so a scenario can
//! check that the core really passed them (or, for the first package, did not).
use extism_pdk::*;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
struct Input {
    order: Order,
    #[serde(default)]
    config: Value,
}

#[derive(Deserialize)]
struct Order {
    #[serde(default)]
    customer_document: Option<String>,
    order_number: String,
    total_cents: i64,
    #[serde(default)]
    customer_email: Option<String>,
    #[serde(default)]
    payment_method: Option<String>,
    #[serde(default)]
    installments: Option<i64>,
    #[serde(default)]
    installment_fee_cents: Option<i64>,
}

#[plugin_fn]
pub fn create_payment(input: String) -> FnResult<String> {
    let input: Input = serde_json::from_str(&input)?;
    let trigger = input
        .config
        .get("decline_trigger")
        .and_then(Value::as_str)
        .unwrap_or("decline")
        .trim()
        .to_lowercase();
    let email = input.order.customer_email.clone().unwrap_or_default().to_lowercase();
    if !trigger.is_empty() && email.contains(&trigger) {
        return Err(Error::msg("payment declined by the fake gateway").into());
    }

    let method = input.order.payment_method.clone().unwrap_or_else(|| "pix".to_string());
    let external_id = format!("harness_{}_{}", input.order.order_number, method);
    let payload = json!({
        "provider": "harness-payment",
        "method": method,
        "payment_url": format!("https://harness.invalid/pay/{external_id}"),
        "amount_cents": input.order.total_cents,
        "installments": input.order.installments.unwrap_or(1),
        "installment_fee_cents": input.order.installment_fee_cents.unwrap_or(0),
        "installments_received": input.order.installments.is_some(),
        "document_received": input.order.customer_document.is_some(),
    });
    Ok(json!({
        "external_id": external_id,
        "status": "pending_payment",
        "payload": payload,
    })
    .to_string())
}

#[derive(Deserialize)]
struct WebhookInput {
    body: String,
}

#[plugin_fn]
pub fn handle_webhook(input: String) -> FnResult<String> {
    let input: WebhookInput = serde_json::from_str(&input)?;
    let body: Value = serde_json::from_str(&input.body)?;
    let external_id = body
        .get("external_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let action = match body.get("status").and_then(Value::as_str) {
        Some("approved") => "mark_paid",
        Some("canceled") => "mark_canceled",
        _ => "ignore",
    };
    Ok(json!({ "external_id": external_id, "action": action }).to_string())
}
