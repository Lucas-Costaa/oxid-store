//! A fake ERP for the harness. On `order.paid` it keeps what the core sent and, with
//! `auto_authorize`, records an invoice. Its webhook shows what it kept, runs the actions it is
//! told to, and plays the return of an OAuth authorization (`GET`). For the throwaway store only.
use extism_pdk::*;
use serde_json::{json, Value};

#[host_fn]
extern "ExtismHost" {
    fn store_get(input: String) -> String;
    fn store_set(input: String) -> String;
}

fn get(key: &str) -> Result<Value, Error> {
    let out = unsafe { store_get(key.to_string())? };
    Ok(serde_json::from_str::<Value>(&out)?["value"].clone())
}

fn set(key: &str, value: Value) -> Result<(), Error> {
    unsafe { store_set(json!({ "key": key, "value": value }).to_string())? };
    Ok(())
}

#[plugin_fn]
pub fn on_event(input: String) -> FnResult<String> {
    let input: Value = serde_json::from_str(&input)?;
    if input["event"]["type"] != "order.paid" {
        return Ok(json!({ "ok": true }).to_string());
    }
    let order_id = input["event"]["entity_id"].as_str().unwrap_or_default().to_string();
    set(
        &format!("order:{order_id}"),
        json!({ "invoice_data": input["invoice_data"], "order": input["order"] }),
    )?;
    let mut actions = vec![json!({
        "type": "set_order_external_id", "order_id": order_id, "external_id": format!("erp-{order_id}")
    })];
    if input["config"]["auto_authorize"] == "yes" {
        actions.push(json!({
            "type": "record_invoice", "order_id": order_id, "status": "authorized",
            "number": "7", "series": "1", "access_key": "35260111222333000181550010000000071000000075",
            "danfe_url": "https://erp.harness.invalid/danfe/7.pdf",
            "xml_url": "https://erp.harness.invalid/xml/7.xml"
        }));
    }
    Ok(json!({ "ok": true, "actions": actions, "note": "kept by the harness ERP" }).to_string())
}

#[plugin_fn]
pub fn on_webhook(input: String) -> FnResult<String> {
    let input: Value = serde_json::from_str(&input)?;
    if input["method"] == "GET" {
        // The owner types `state` in the settings and puts it in the authorization address.
        let state = input["config"]["oauth_state"].as_str().unwrap_or_default();
        if state.is_empty() || input["query"]["state"] != state {
            return Ok(json!({ "ok": false, "status": 403, "response": { "error": "bad state" } })
                .to_string());
        }
        set("secret:oauth", json!({ "code": input["query"]["code"] }))?;
        let kept = get("secret:oauth")?;
        return Ok(json!({ "ok": true, "response": { "connected": kept["code"] == input["query"]["code"] },
            // Never run from a browser request.
            "actions": [{ "type": "set_order_external_id",
                          "order_id": input["query"]["order_id"], "external_id": "from-get" }] })
        .to_string());
    }
    let body: Value = serde_json::from_str(input["body"].as_str().unwrap_or("{}"))?;
    if let Some(order_id) = body["seen"].as_str() {
        return Ok(json!({ "ok": true, "response": { "seen": get(&format!("order:{order_id}"))? } })
            .to_string());
    }
    Ok(json!({ "ok": true, "actions": body["actions"] }).to_string())
}
