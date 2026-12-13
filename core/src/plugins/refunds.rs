//! Estorno pelo plugin de pagamento que recebeu o pedido. A exportação `refund_payment` é opcional.

use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    models::plugins as plugins_model,
    plugins::{crypto, manager, wasm_host},
};

const EXPORT: &str = "refund_payment";

#[derive(Clone, Debug, Deserialize)]
pub struct RefundOutcome {
    /// `completed`, `pending` ou `failed`.
    pub status: String,
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

async fn active_payment_plugin(ctx: &AppContext, slug: &str) -> Result<plugins_model::Model> {
    plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .filter(plugins_model::Column::PluginType.eq("payment"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::BadRequest(format!("active payment plugin '{slug}' not found")))
}

pub async fn ensure_supported(ctx: &AppContext, slug: &str) -> Result<()> {
    if slug == "pix-mock" && manager::mock_payments_enabled() {
        return Ok(());
    }
    let model = active_payment_plugin(ctx, slug).await?;
    let path = manager::plugins_base_path(ctx)
        .join(&model.slug)
        .join("plugin.wasm");
    let wasm = tokio::fs::read(path)
        .await
        .map_err(|e| Error::string(&format!("failed to read plugin: {e}")))?;
    if wasm_host::missing_exports(wasm, vec![EXPORT], vec![])
        .await?
        .is_empty()
    {
        Ok(())
    } else {
        Err(Error::BadRequest(format!(
            "payment plugin '{slug}' cannot refund; refund in the gateway and record it as manual"
        )))
    }
}

pub async fn refund(ctx: &AppContext, slug: &str, mut request: Value) -> Result<RefundOutcome> {
    if slug == "pix-mock" {
        return Ok(RefundOutcome {
            status: "completed".to_string(),
            external_id: Some(format!(
                "mock-{}",
                request["refund_id"].as_str().unwrap_or("")
            )),
            error: None,
        });
    }
    let model = active_payment_plugin(ctx, slug).await?;
    let manifest = manager::parse_manifest(model.manifest.clone())?;
    request["config"] = crypto::decrypt_config(&model.config_encrypted)?;
    let output = wasm_host::call_extism_json(
        manager::plugins_base_path(ctx)
            .join(&model.slug)
            .join("plugin.wasm"),
        manager::egress(ctx, &model, &manifest, manifest.permissions.clone()).await?,
        EXPORT.to_string(),
        json!(request),
    )
    .await?;
    let outcome: RefundOutcome = serde_json::from_value(output)
        .map_err(|e| Error::string(&format!("invalid refund_payment output: {e}")))?;
    if !matches!(outcome.status.as_str(), "completed" | "pending" | "failed") {
        return Err(Error::string("refund_payment returned an unknown status"));
    }
    Ok(outcome)
}
