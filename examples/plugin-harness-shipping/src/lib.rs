//! Fixed shipping rates for the development harness. No network.
//!
//! `config.mode` picks the behaviour: `ok` (default) returns two fixed rates, `fail` returns an
//! error (to test what the checkout does when a shipping plugin breaks), and `fallback` acts as a
//! carrier that is down and answers with one fixed fallback rate.
use extism_pdk::*;
use serde_json::{json, Value};

#[plugin_fn]
pub fn calculate_rates(input: String) -> FnResult<String> {
    let input: Value = serde_json::from_str(&input)?;
    let mode = input
        .get("config")
        .and_then(|c| c.get("mode"))
        .and_then(Value::as_str)
        .unwrap_or("ok");
    let rates = match mode {
        "fail" => return Err(Error::msg("harness shipping plugin failed on purpose").into()),
        "fallback" => json!([
            { "service_code": "HARNESS-FALLBACK", "service_name": "Fallback rate", "price_cents": 2500, "estimated_days": 10 }
        ]),
        "weight" => {
            let weight = input["items"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| {
                    item["quantity"].as_i64().unwrap_or(0)
                        * item["weight_grams"].as_i64().unwrap_or(0)
                })
                .sum::<i64>();
            json!([
                { "service_code": "HARNESS-WEIGHT", "service_name": "Weight-based rate", "price_cents": weight, "estimated_days": 5 }
            ])
        }
        _ => json!([
            { "service_code": "HARNESS-STD", "service_name": "Standard", "price_cents": 1500, "estimated_days": 5 },
            { "service_code": "HARNESS-EXP", "service_name": "Express", "price_cents": 3000, "estimated_days": 2 }
        ]),
    };
    Ok(rates.to_string())
}
