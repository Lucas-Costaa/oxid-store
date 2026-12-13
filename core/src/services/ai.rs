//! AI provider integration. The core forwards chat turns to the active `ai` plugin
//! so the owner's API key never leaves the server.

use loco_rs::prelude::*;
use serde_json::Value;

use crate::{
    controllers::admin::mcp,
    plugins::{
        crypto, manager,
        traits::{AiChatInput, AiChatOutput, AiRole, AiTool},
        wasm_host,
    },
};

/// Parses a `chat` export response from an `ai` plugin.
/// Provider errors returned as `{ "error": "..." }` become a readable error.
pub(crate) fn parse_chat_output(value: Value) -> Result<AiChatOutput> {
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        let reason = error.trim();
        let message = if reason.is_empty() {
            "AI provider returned an error".to_string()
        } else {
            format!("AI provider error: {reason}")
        };
        return Err(Error::BadRequest(message));
    }

    let parsed: AiChatOutput = serde_json::from_value(value)
        .map_err(|e| Error::BadRequest(format!("invalid response from AI provider: {e}")))?;

    if parsed.message.role != AiRole::Assistant {
        return Err(Error::BadRequest(
            "AI provider must return an assistant message".to_string(),
        ));
    }

    Ok(parsed)
}

/// Sends a chat turn to the active `ai` plugin (the most recently updated active one).
pub async fn chat(ctx: &AppContext, mut input: AiChatInput) -> Result<AiChatOutput> {
    let model = manager::active_ai_plugin(ctx)
        .await?
        .ok_or_else(|| Error::BadRequest("no AI provider is active".to_string()))?;

    let manifest = manager::parse_manifest(model.manifest.clone())?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let allowed_hosts = manager::storage_allowed_hosts(&manifest, &config);
    let egress = manager::egress(ctx, &model, &manifest, allowed_hosts).await?;
    input.config = config;

    let payload = serde_json::to_value(&input)
        .map_err(|e| Error::string(&format!("failed to serialize AI chat input: {e}")))?;

    let output = wasm_host::call_extism_json(
        manager::plugins_base_path(ctx)
            .join(&model.slug)
            .join("plugin.wasm"),
        egress,
        "chat".to_string(),
        payload,
    )
    .await?;

    parse_chat_output(output)
}

/// Returns the store tools allowed by `scopes`, reusing the MCP tool definitions.
pub fn tool_catalog<S: AsRef<str>>(scopes: &[S]) -> Vec<AiTool> {
    mcp::all_tools()
        .into_iter()
        .filter_map(|(_, def)| {
            let name = def.get("name")?.as_str()?.to_string();
            let required = mcp::required_scope_for_tool(&name)?;
            if !scopes.iter().any(|s| s.as_ref() == required) {
                return None;
            }
            let description = def.get("description")?.as_str()?.to_string();
            let input_schema = def.get("inputSchema")?.clone();
            Some(AiTool {
                name,
                description,
                input_schema,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::traits::AiStopReason;
    use serde_json::json;

    #[test]
    fn tool_catalog_filters_by_scope() {
        assert!(tool_catalog::<&str>(&[]).is_empty());
        assert!(tool_catalog(&["unknown_scope"]).is_empty());

        let orders_tools = tool_catalog(&["orders"]);
        assert!(!orders_tools.is_empty());
        let names: Vec<&str> = orders_tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"get_dashboard_stats"));
        assert!(names.contains(&"list_orders"));
        assert!(!names.contains(&"list_products"));
        assert!(!names.contains(&"list_plugins"));
        for tool in &orders_tools {
            assert_eq!(mcp::required_scope_for_tool(&tool.name), Some("orders"));
            assert!(!tool.description.is_empty());
            assert!(tool.input_schema.is_object());
        }

        let multi = tool_catalog(&["orders".to_string(), "discounts".to_string()]);
        let multi_names: Vec<&str> = multi.iter().map(|t| t.name.as_str()).collect();
        assert!(multi_names.contains(&"list_orders"));
        assert!(multi_names.contains(&"list_discounts"));
        assert!(!multi_names.contains(&"list_customers"));
    }

    #[test]
    fn parse_chat_output_handles_success_and_provider_error() {
        let ok = parse_chat_output(json!({
            "message": { "role": "assistant", "content": "ok" },
            "stop": "end",
            "usage": { "input_tokens": 10, "output_tokens": 2 }
        }))
        .unwrap();
        assert_eq!(ok.message.content, "ok");
        assert_eq!(ok.stop, AiStopReason::End);
        assert_eq!(ok.usage.input_tokens, 10);
        assert_eq!(ok.usage.output_tokens, 2);

        let err = parse_chat_output(json!({ "error": "invalid API key" })).unwrap_err();
        assert!(err.to_string().contains("invalid API key"));

        let bad_role = parse_chat_output(json!({
            "message": { "role": "user", "content": "wrong" },
            "stop": "end",
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        }));
        assert!(bad_role.is_err());
    }
}
