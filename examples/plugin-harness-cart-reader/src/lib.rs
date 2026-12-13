//! Shows in a customer panel what the core lets a plugin read, for the development harness.
use extism_pdk::*;
use serde_json::{json, Value};

#[host_fn]
extern "ExtismHost" {
    fn read_carts(body: String) -> String;
    fn read_customer_cart(body: String) -> String;
}

#[plugin_fn]
pub fn admin_panel(_input: String) -> FnResult<String> {
    let abandoned: Value = serde_json::from_str(&unsafe {
        read_carts(json!({ "idle_minutes": 1, "limit": 100 }).to_string())?
    })?;
    let own: Value = serde_json::from_str(&unsafe { read_customer_cart(String::new())? })?;
    let rows: Vec<Value> = abandoned["carts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!([c["customer"]["email"]]))
        .collect();
    Ok(json!({ "blocks": [
        { "type": "table", "columns": ["email"], "rows": rows },
        { "type": "text", "text": format!("marketing_consent={}", own["cart"]["marketing_consent"]) },
    ] })
    .to_string())
}
