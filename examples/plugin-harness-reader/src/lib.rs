//! Lets a harness scenario call the read host functions through the plugin webhook and see the
//! replies. A real plugin must never answer an unauthenticated webhook with store data.
use extism_pdk::*;
use serde_json::{json, Value};

#[host_fn]
extern "ExtismHost" {
    fn read_orders(input: String) -> String;
    fn read_products(input: String) -> String;
}

/// Body: `{"function": "read_orders" | "read_products", "input": {...}}`.
#[plugin_fn]
pub fn on_webhook(input: String) -> FnResult<String> {
    let request: Value = serde_json::from_str(&input)?;
    let body: Value = serde_json::from_str(request["body"].as_str().unwrap_or("{}"))?;
    let arg = match &body["input"] {
        Value::Null => String::new(),
        other => other.to_string(),
    };
    let reply = match body["function"].as_str() {
        Some("read_orders") => unsafe { read_orders(arg)? },
        Some("read_products") => unsafe { read_products(arg)? },
        _ => return Ok(json!({ "ok": false }).to_string()),
    };
    let reply: Value = serde_json::from_str(&reply)?;
    Ok(json!({ "response": reply }).to_string())
}
