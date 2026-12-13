//! Makes the request the harness asks for, so a scenario can check which hosts the core lets a
//! plugin reach and what it records. `self_test` fails when `config.fail_self_test` is `yes`.
use extism_pdk::*;
use serde_json::{json, Value};

#[plugin_fn]
pub fn on_webhook(input: String) -> FnResult<String> {
    let input: Value = serde_json::from_str(&input)?;
    let body: Value = serde_json::from_str(input["body"].as_str().unwrap_or("{}"))?;
    let url = body["url"].as_str().unwrap_or_default();
    let request = HttpRequest::new(url).with_method("POST");
    let response = http::request::<String>(&request, Some("harness-secret-body".to_string()))?;
    Ok(json!({ "ok": true, "response": { "status": response.status_code() } }).to_string())
}

#[plugin_fn]
pub fn self_test(input: String) -> FnResult<String> {
    let input: Value = serde_json::from_str(&input)?;
    let fail = input["config"]["fail_self_test"].as_str() == Some("yes");
    Ok(json!({ "ok": !fail, "error": "harness self_test failed on purpose" }).to_string())
}
