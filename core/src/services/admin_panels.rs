//! Painéis que plugins desenham nas telas do Admin. O plugin devolve uma descrição em JSON, feita
//! de poucos tipos de bloco; o núcleo valida e limita tudo, e o Admin desenha com componentes
//! próprios. Um plugin nunca envia HTML, estilo nem código de interface.

use loco_rs::prelude::*;
use sea_orm::EntityTrait;
use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::users,
    plugins::{crypto, manager, wasm_host},
    services::integrations,
};

pub const SLOT_CUSTOMER_DETAIL: &str = "customer.detail";

const MAX_BLOCKS: usize = 20;
const MAX_TEXT_CHARS: usize = 2000;
const MAX_LABEL_CHARS: usize = 120;
const MAX_CELL_CHARS: usize = 200;
const MAX_STATS: usize = 8;
const MAX_COLUMNS: usize = 8;
const MAX_ROWS: usize = 50;

#[derive(Debug, Serialize)]
pub struct PanelView {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub title: String,
    pub blocks: Vec<Value>,
    /// Texto genérico quando o plugin falhou ou devolveu algo inválido. Nunca o erro interno.
    pub error: Option<String>,
}

fn clip(value: &Value, max: usize) -> String {
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    };
    text.chars().take(max).collect()
}

fn texts(value: &Value, max_items: usize, max_chars: usize) -> Vec<String> {
    value
        .as_array()
        .map(|list| list.iter().take(max_items).map(|v| clip(v, max_chars)).collect())
        .unwrap_or_default()
}

/// Aceita só os tipos de bloco conhecidos e reescreve cada um com os limites do núcleo.
/// Um tipo desconhecido recusa o painel inteiro, para o autor perceber o erro.
pub fn sanitize_blocks(output: &Value) -> std::result::Result<Vec<Value>, String> {
    let blocks = output["blocks"]
        .as_array()
        .ok_or_else(|| "panel output needs a 'blocks' list".to_string())?;
    if blocks.len() > MAX_BLOCKS {
        return Err(format!("a panel has at most {MAX_BLOCKS} blocks"));
    }
    blocks
        .iter()
        .map(|block| match block["type"].as_str() {
            Some("text") => Ok(json!({ "type": "text", "text": clip(&block["text"], MAX_TEXT_CHARS) })),
            Some("notice") => {
                let tone = match block["tone"].as_str() {
                    Some("warn") => "warn",
                    Some("ok") => "ok",
                    _ => "info",
                };
                Ok(json!({ "type": "notice", "tone": tone, "text": clip(&block["text"], MAX_TEXT_CHARS) }))
            }
            Some("stats") => {
                let items: Vec<Value> = block["items"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .take(MAX_STATS)
                            .map(|i| {
                                json!({
                                    "label": clip(&i["label"], MAX_LABEL_CHARS),
                                    "value": clip(&i["value"], MAX_LABEL_CHARS),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(json!({ "type": "stats", "items": items }))
            }
            Some("table") => {
                let columns = texts(&block["columns"], MAX_COLUMNS, MAX_LABEL_CHARS);
                let rows: Vec<Vec<String>> = block["rows"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .take(MAX_ROWS)
                            .map(|row| texts(row, columns.len(), MAX_CELL_CHARS))
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(json!({ "type": "table", "columns": columns, "rows": rows }))
            }
            other => Err(format!("unknown block type {:?}", other.unwrap_or("(missing)"))),
        })
        .collect()
}

/// Os painéis de todos os plugins ativos que pediram `slot`, para o cliente `customer_id`.
pub async fn customer_panels(ctx: &AppContext, customer_id: Uuid) -> Result<Vec<PanelView>> {
    let user = users::Entity::find_by_id(customer_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if user.role != "customer" {
        return Err(Error::NotFound);
    }

    let mut views = Vec::new();
    for plugin in integrations::active(&ctx.db).await? {
        let titles: Vec<String> = plugin
            .manifest
            .admin_panels()
            .into_iter()
            .filter(|p| p.slot == SLOT_CUSTOMER_DETAIL)
            .map(|p| p.title.clone())
            .collect();
        for title in titles {
            let mut view = PanelView {
                plugin_slug: plugin.model.slug.clone(),
                plugin_name: plugin.model.name.clone(),
                title,
                blocks: Vec::new(),
                error: None,
            };
            match render(ctx, &plugin, customer_id).await {
                Ok(blocks) => view.blocks = blocks,
                Err(message) => view.error = Some(message),
            }
            views.push(view);
        }
    }
    Ok(views)
}

async fn render(
    ctx: &AppContext,
    plugin: &integrations::Integration,
    customer_id: Uuid,
) -> std::result::Result<Vec<Value>, String> {
    let config = crypto::decrypt_config(&plugin.model.config_encrypted).map_err(|err| {
        tracing::warn!(plugin = %plugin.model.slug, error = %err, "panel config unreadable");
        "This panel is unavailable right now.".to_string()
    })?;
    let quota_bytes = plugin.manifest.storage_quota_bytes();
    let read = plugin.manifest.read_resources();
    let access = wasm_host::HostAccess {
        db: ctx.db.clone(),
        plugin_id: plugin.model.id,
        slug: plugin.model.slug.clone(),
        quota_bytes,
        read_carts: read.contains(&"carts"),
        read_orders: read.contains(&"orders"),
        read_products: read.contains(&"products"),
        scope_customer: Some(customer_id),
    };
    let input = json!({
        "slot": SLOT_CUSTOMER_DETAIL,
        "context": { "customer_id": customer_id },
        "config": config,
    });
    let egress = manager::egress(ctx, &plugin.model, &plugin.manifest, plugin.manifest.permissions.clone())
        .await
        .map_err(|err| {
            tracing::warn!(plugin = %plugin.model.slug, error = %err, "panel hosts unreadable");
            "This panel is unavailable right now.".to_string()
        })?;
    let output = wasm_host::call_extism_json_with_host(
        manager::plugins_base_path(ctx)
            .join(&plugin.model.slug)
            .join("plugin.wasm"),
        egress,
        "admin_panel".to_string(),
        input,
        Some(access),
    )
    .await
    .map_err(|err| {
        tracing::warn!(plugin = %plugin.model.slug, error = %err, "admin panel call failed");
        "This panel is unavailable right now.".to_string()
    })?;
    sanitize_blocks(&output).map_err(|reason| {
        tracing::warn!(plugin = %plugin.model.slug, %reason, "admin panel output refused");
        format!("This panel returned something the Admin cannot show ({reason}).")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_blocks_are_rewritten_with_limits() {
        let long = "x".repeat(5000);
        let out = sanitize_blocks(&json!({ "blocks": [
            { "type": "text", "text": long, "html": "<script>" },
            { "type": "notice", "tone": "danger", "text": "hi" },
            { "type": "stats", "items": [{ "label": "Itens", "value": 3 }] },
            { "type": "table", "columns": ["a", "b"], "rows": [["1", 2, "extra"]] },
        ]}))
        .unwrap();
        assert_eq!(out[0]["text"].as_str().unwrap().chars().count(), MAX_TEXT_CHARS);
        assert!(out[0].get("html").is_none());
        assert_eq!(out[1]["tone"], "info");
        assert_eq!(out[2]["items"][0]["value"], "3");
        assert_eq!(out[3]["rows"][0], json!(["1", "2"]));
    }

    #[test]
    fn unknown_block_refuses_the_whole_panel() {
        let err = sanitize_blocks(&json!({ "blocks": [{ "type": "script", "src": "x" }] })).unwrap_err();
        assert!(err.contains("script"));
        assert!(sanitize_blocks(&json!({})).is_err());
    }

    #[test]
    fn size_caps_hold() {
        let many: Vec<Value> = (0..MAX_BLOCKS + 1).map(|_| json!({ "type": "text", "text": "a" })).collect();
        assert!(sanitize_blocks(&json!({ "blocks": many })).is_err());
        let rows: Vec<Value> = (0..200).map(|_| json!(["a"])).collect();
        let out = sanitize_blocks(&json!({ "blocks": [{ "type": "table", "columns": ["c"], "rows": rows }] })).unwrap();
        assert_eq!(out[0]["rows"].as_array().unwrap().len(), MAX_ROWS);
    }
}
