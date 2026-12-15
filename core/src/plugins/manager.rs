use std::{collections::HashSet, path::PathBuf};

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    models::{plugins as plugins_model, product_variants, products},
    plugins::{
        crypto, data_migration,
        local_storage::LocalStorageProvider,
        manifest::{default_category, parse_plugin_zip, PluginManifest},
        versions,
        pix_mock::PixMockProvider,
        traits::{
            AddressLookup, AiChatInput, AiMessage, AiRole, PaymentProvider, ShippingItem,
            ShippingProvider, ShippingRate, StorageProvider,
        },
        outbound::{self, Egress},
        wasm_host::{self, ExtismPaymentProvider, ExtismShippingProvider, ExtismStorageProvider},
    },
    services::{
        audit::{self, AuditActor},
        catalog::AFFILIATE_PRODUCT_TYPE,
        storage, store_settings, versioning,
    },
};

#[derive(Clone, Debug, Serialize)]
pub struct PluginView {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub plugin_type: String,
    pub is_active: bool,
    pub manifest: PluginManifest,
    /// Configuração com os segredos mascarados.
    pub config: Value,
    /// Campos obrigatórios ainda vazios. O plugin não pode ser ativado enquanto houver algum.
    pub missing_config: Vec<String>,
    /// Só para `storage`, `address`, `email` e `ai`, em que um único plugin ativo responde.
    pub in_use: bool,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct TogglePluginInput {
    pub is_active: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ShippingRatesInput {
    #[serde(default)]
    pub origin_zip: Option<String>,
    pub dest_zip: String,
    pub items: Vec<ShippingItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginShippingQuote {
    pub plugin_slug: String,
    pub plugin_name: String,
    pub rates: Vec<ShippingRate>,
    /// Set when the plugin failed: a short generic text for the shopper, never the plugin's error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// What the shopper sees when a shipping plugin fails. The real error stays in the server log.
pub const SHIPPING_UNAVAILABLE_MESSAGE: &str =
    "Shipping is unavailable right now. Try again or contact the store.";

/// 503 with a generic body, for a shipping plugin that failed.
pub fn shipping_unavailable() -> Error {
    Error::CustomError(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        loco_rs::controller::ErrorDetail::new("shipping_unavailable", SHIPPING_UNAVAILABLE_MESSAGE),
    )
}

/// Para onde o plugin instalado pode falar, a partir dos `hosts` que o tipo dele libera.
pub(crate) async fn egress(
    ctx: &AppContext,
    model: &plugins_model::Model,
    manifest: &PluginManifest,
    hosts: Vec<String>,
) -> Result<Egress> {
    Egress::for_plugin(&ctx.db, model.id, &model.slug, manifest, hosts).await
}

/// Enquanto a versão nova não foi aprovada, ela só fala com o que a instalada já usava.
pub(crate) async fn egress_before_approval(
    ctx: &AppContext,
    before: &plugins_model::Model,
    next: &PluginManifest,
    hosts: Vec<String>,
) -> Result<Egress> {
    let current = parse_manifest(before.manifest.clone())?;
    let reads = next.reads_store_data();
    let known = if reads || current.reads_store_data() {
        outbound::approved_hosts(&ctx.db, before.id).await?
    } else {
        let config = crypto::decrypt_config(&before.config_encrypted)?;
        storage_allowed_hosts(&current, &config)
    };
    Ok(Egress::new(ctx.db.clone(), &before.slug, outbound::keep_only(hosts, &known), reads))
}

/// Chama `self_test` na versão nova. Se falhar, nada muda e a que está ligada continua.
async fn test_new_version(
    ctx: &AppContext,
    before: &plugins_model::Model,
    next: &PluginManifest,
    wasm: &[u8],
    config: &Value,
    actor: &AuditActor,
) -> Result<()> {
    let hosts = storage_allowed_hosts(next, config);
    let egress = egress_before_approval(ctx, before, next, hosts).await?;
    let outcome = wasm_host::self_test(
        wasm.to_vec(),
        next.host_function_names(),
        egress,
        json!({ "config": config }),
    )
    .await;
    let Err(err) = outcome else { return Ok(()) };
    audit::record(
        &ctx.db,
        actor,
        "plugin.self_test_failed",
        "plugin",
        before.slug.clone(),
        json!({ "version": next.version, "running_version": before.version }),
    )
    .await?;
    let reason = match &err {
        Error::BadRequest(message) => message.clone(),
        _ => "the test could not run".to_string(),
    };
    Err(Error::BadRequest(format!(
        "version {} was not installed, {} keeps running: {reason}",
        next.version, before.version
    )))
}

pub fn plugins_base_path(ctx: &AppContext) -> PathBuf {
    storage::plugins_dir(ctx)
}

/// Lê um manifest salvo, completando campos que versões antigas não tinham.
pub fn parse_manifest(raw: Value) -> Result<PluginManifest> {
    let mut manifest: PluginManifest = serde_json::from_value(raw)
        .map_err(|e| Error::string(&format!("corrupted plugin manifest in db: {e}")))?;
    if manifest.category.is_empty() {
        manifest.category = default_category(&manifest.plugin_type).to_string();
    }
    Ok(manifest)
}

fn to_plugin_view(model: plugins_model::Model) -> Result<PluginView> {
    let manifest = parse_manifest(model.manifest.clone())?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let missing_config = manifest.missing_required(&config);
    let config = manifest.mask_secrets(config);

    Ok(PluginView {
        id: model.id,
        slug: model.slug,
        name: model.name,
        version: model.version,
        plugin_type: model.plugin_type,
        is_active: model.is_active,
        manifest,
        config,
        missing_config,
        in_use: false,
        created_at: model.created_at,
        updated_at: model.updated_at,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct InstalledSummary {
    pub version: String,
    pub plugin_type: String,
    pub is_active: bool,
}

/// Resultado da conferência de um pacote antes da instalação.
#[derive(Clone, Debug, Serialize)]
pub struct PluginInspection {
    pub manifest: PluginManifest,
    pub wasm_size: usize,
    pub sha256: String,
    pub required_exports: Vec<String>,
    pub missing_exports: Vec<String>,
    pub installed: Option<InstalledSummary>,
    /// Domínios que a versão instalada não tinha (todos, se for instalação nova).
    pub new_permissions: Vec<String>,
    /// A instalação vai desativar o plugin até o lojista revisar e reativar.
    pub will_deactivate: bool,
    /// `new`, `update`, `downgrade`, `reinstall` ou `conflict`.
    pub change: String,
    /// Muda o formato dos dados guardados pelo plugin (`data_version`); `None` se não muda.
    pub data_change: Option<data_migration::DataChange>,
    /// Preenchido quando este core é antigo demais para o pacote.
    pub incompatible: Option<String>,
}

/// Mudança de tipo ou de domínios exige nova ativação.
fn needs_reactivation(old: &plugins_model::Model, new: &PluginManifest) -> bool {
    old.plugin_type != new.plugin_type || !added_permissions(Some(old), new).is_empty()
}

fn added_permissions(old: Option<&plugins_model::Model>, new: &PluginManifest) -> Vec<String> {
    let known: Vec<String> = old
        .and_then(|m| serde_json::from_value::<PluginManifest>(m.manifest.clone()).ok())
        .map(|m| m.grants())
        .unwrap_or_default();
    new.grants()
        .into_iter()
        .filter(|p| !known.contains(p))
        .collect()
}

/// Confere um pacote sem gravar nada.
pub async fn inspect_plugin_package(ctx: &AppContext, zip_bytes: Vec<u8>) -> Result<PluginInspection> {
    let sha256 = format!("{:x}", Sha256::digest(&zip_bytes));
    let pkg = parse_plugin_zip(zip_bytes)?;
    let required = pkg.manifest.required_exports();
    let wasm_size = pkg.wasm_bytes.len();
    let content = versions::content_hash(&pkg.manifest, &pkg.wasm_bytes)?;
    let missing_exports = wasm_host::missing_exports(
        pkg.wasm_bytes,
        required.clone(),
        pkg.manifest.host_function_names(),
    )
    .await?;

    let existing = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(&pkg.manifest.slug))
        .one(&ctx.db)
        .await?;

    let same_content = match &existing {
        Some(model) => {
            versions::ensure_current(ctx, model).await?;
            versions::find(ctx, model.id, &pkg.manifest.version)
                .await?
                .map(|row| row.sha256 == content)
        }
        None => None,
    };
    let change = versioning::change(
        existing.as_ref().map(|m| m.version.as_str()),
        &pkg.manifest.version,
        same_content,
    )
    .to_string();
    let incompatible = versioning::incompatibility(pkg.manifest.min_oxidstore_version.as_deref());

    let data_change = data_migration::planned_change(&ctx.db, existing.as_ref(), &pkg.manifest).await?;

    Ok(PluginInspection {
        change,
        data_change,
        incompatible,
        wasm_size,
        sha256,
        required_exports: required.iter().map(|s| (*s).to_string()).collect(),
        missing_exports,
        new_permissions: added_permissions(existing.as_ref(), &pkg.manifest),
        will_deactivate: match existing.as_ref() {
            Some(m) if m.is_active => {
                let saved = crypto::decrypt_config(&m.config_encrypted)?;
                needs_reactivation(m, &pkg.manifest)
                    || !pkg.manifest.missing_required(&saved).is_empty()
            }
            _ => false,
        },
        installed: existing.map(|m| InstalledSummary {
            version: m.version,
            plugin_type: m.plugin_type,
            is_active: m.is_active,
        }),
        manifest: pkg.manifest,
    })
}

/// Instala ou atualiza um pacote `.zip`/`.oxid` em `storage/plugins/{slug}` e registra no banco.
pub async fn install_plugin_package(
    ctx: &AppContext,
    zip_bytes: Vec<u8>,
    actor: &AuditActor,
) -> Result<PluginView> {
    let pkg = parse_plugin_zip(zip_bytes)?;
    let next = pkg.manifest;

    if let Some(reason) = versioning::incompatibility(next.min_oxidstore_version.as_deref()) {
        return Err(Error::BadRequest(reason));
    }
    let missing = wasm_host::missing_exports(
        pkg.wasm_bytes.clone(),
        next.required_exports(),
        next.host_function_names(),
    )
    .await?;
    if !missing.is_empty() {
        return Err(Error::BadRequest(format!(
            "plugin.wasm is missing exports required by type '{}': {}",
            next.plugin_type,
            missing.join(", ")
        )));
    }

    let existing = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(&next.slug))
        .one(&ctx.db)
        .await?;

    let before_meta = existing.as_ref().map(|m| {
        json!({
            "name": m.name,
            "version": m.version,
            "plugin_type": m.plugin_type,
            "is_active": m.is_active,
        })
    });

    let config = match &existing {
        Some(model) => {
            versions::ensure_current(ctx, model).await?;
            let stored = versions::find(ctx, model.id, &next.version).await?;
            let hash = versions::content_hash(&next, &pkg.wasm_bytes)?;
            if stored.as_ref().is_some_and(|row| row.sha256 != hash) {
                return Err(Error::BadRequest(format!(
                    "version {} already exists with different content; bump the version",
                    next.version
                )));
            }
            let current = parse_manifest(model.manifest.clone())?;
            let saved = crypto::decrypt_config(&model.config_encrypted)?;
            let snapshot = stored
                .map(|row| crypto::decrypt_config(&row.config_encrypted))
                .transpose()?;
            versions::snapshot_config(ctx, model).await?;
            current.carry_config(&saved, &next, snapshot.as_ref())
        }
        None => {
            // Popula defaults do config_schema na primeira instalação
            let defaults: serde_json::Map<String, Value> = next
                .config_schema
                .iter()
                .filter_map(|f| f.default.clone().map(|d| (f.key.clone(), d)))
                .collect();
            Value::Object(defaults)
        }
    };

    if let Some(before) = existing
        .as_ref()
        .filter(|m| m.is_active && m.version != next.version)
    {
        // Sem os campos obrigatórios não há o que testar; o plugin será desligado de todo modo.
        if next.missing_required(&config).is_empty() {
            test_new_version(ctx, before, &next, &pkg.wasm_bytes, &config, actor).await?;
        }
    }

    let view = data_migration::apply_with_data(ctx, existing, &next, &pkg.wasm_bytes, config, false, actor).await?;
    let after_meta = json!({
        "name": view.name,
        "version": view.version,
        "plugin_type": view.plugin_type,
        "is_active": view.is_active,
    });
    let diff = audit::diff_objects(&before_meta.unwrap_or_else(|| json!({})), &after_meta);
    audit::record(
        &ctx.db,
        actor,
        "plugin.install",
        "plugin",
        view.slug.clone(),
        diff,
    )
    .await?;

    Ok(view)
}

/// Coloca `next` em uso: arquivos ativos, linha do plugin e histórico.
pub async fn apply_version(
    ctx: &AppContext,
    existing: Option<plugins_model::Model>,
    next: &PluginManifest,
    wasm: &[u8],
    config: Value,
) -> Result<PluginView> {
    let plugin_dir = plugins_base_path(ctx).join(&next.slug);
    tokio::fs::create_dir_all(&plugin_dir)
        .await
        .map_err(|e| Error::string(&format!("failed to create plugin dir: {e}")))?;
    tokio::fs::write(plugin_dir.join("manifest.json"), serde_json::to_vec_pretty(next)?)
        .await
        .map_err(|e| Error::string(&format!("failed to write manifest.json: {e}")))?;
    tokio::fs::write(plugin_dir.join("plugin.wasm"), wasm)
        .await
        .map_err(|e| Error::string(&format!("failed to write plugin.wasm: {e}")))?;

    let manifest_json = serde_json::to_value(next)?;
    let encrypted = crypto::encrypt_config(&config)?;
    let now = Utc::now().fixed_offset();

    let saved = if let Some(model) = existing {
        let deactivate = needs_reactivation(&model, next) || !next.missing_required(&config).is_empty();
        let mut active: plugins_model::ActiveModel = model.into();
        if deactivate {
            active.is_active = Set(false);
        }
        active.name = Set(next.name.clone());
        active.version = Set(next.version.clone());
        active.plugin_type = Set(next.plugin_type.clone());
        active.manifest = Set(manifest_json);
        active.config_encrypted = Set(encrypted);
        active.updated_at = Set(now);
        active.update(&ctx.db).await?
    } else {
        plugins_model::ActiveModel {
            id: Set(Uuid::new_v4()),
            slug: Set(next.slug.clone()),
            name: Set(next.name.clone()),
            version: Set(next.version.clone()),
            plugin_type: Set(next.plugin_type.clone()),
            is_active: Set(false),
            manifest: Set(manifest_json),
            config_encrypted: Set(encrypted),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&ctx.db)
        .await?
    };

    versions::record(ctx, &saved, next, wasm).await?;
    versions::prune(ctx, &saved).await?;
    to_plugin_view(saved)
}

pub async fn list_plugins(ctx: &AppContext) -> Result<Vec<PluginView>> {
    let rows = plugins_model::Entity::find()
        .order_by_asc(plugins_model::Column::Name)
        .all(&ctx.db)
        .await?;

    let mut views = rows
        .into_iter()
        .map(to_plugin_view)
        .collect::<Result<Vec<_>>>()?;
    mark_in_use(&mut views);
    Ok(views)
}

/// Espelha a escolha de `resolve_active_storage_provider` e `lookup_address`:
/// entre os ativos do tipo, vale o atualizado por último.
fn mark_in_use(views: &mut [PluginView]) {
    for kind in ["storage", "address", "email", "ai"] {
        let current = views
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_active && v.plugin_type == kind)
            .max_by_key(|(_, v)| v.updated_at)
            .map(|(i, _)| i);
        if let Some(i) = current {
            views[i].in_use = true;
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginDetail {
    #[serde(flatten)]
    pub plugin: PluginView,
    pub wasm_size: usize,
    pub sha256: String,
    pub required_exports: Vec<String>,
    pub missing_exports: Vec<String>,
}

pub async fn find_plugin(ctx: &AppContext, slug: &str) -> Result<plugins_model::Model> {
    plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)
}

pub async fn get_plugin_detail(ctx: &AppContext, slug: &str) -> Result<PluginDetail> {
    let plugin = list_plugins(ctx)
        .await?
        .into_iter()
        .find(|p| p.slug == slug)
        .ok_or_else(|| Error::NotFound)?;
    let wasm = tokio::fs::read(plugins_base_path(ctx).join(&plugin.slug).join("plugin.wasm"))
        .await
        .map_err(|e| Error::string(&format!("failed to read plugin.wasm: {e}")))?;
    let wasm_size = wasm.len();
    let sha256 = format!("{:x}", Sha256::digest(&wasm));
    let required = plugin.manifest.required_exports();
    let missing_exports = wasm_host::missing_exports(
        wasm,
        required.clone(),
        plugin.manifest.host_function_names(),
    )
    .await?;

    Ok(PluginDetail {
        plugin,
        wasm_size,
        sha256,
        required_exports: required.iter().map(|s| (*s).to_string()).collect(),
        missing_exports,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginTestResult {
    pub ok: bool,
    pub function: String,
    pub duration_ms: u128,
    pub output: Option<Value>,
    pub error: Option<String>,
}

/// Executa a função do plugin com a configuração salva, mesmo inativo.
/// Só tipos de consulta: testar `payment` ou `storage` criaria cobranças ou objetos reais.
pub async fn test_plugin(ctx: &AppContext, slug: &str, mut input: Value) -> Result<PluginTestResult> {
    let model = find_plugin(ctx, slug).await?;
    let function = match model.plugin_type.as_str() {
        "address" => "lookup_address",
        "shipping" => "calculate_rates",
        "email" => "send_email",
        "ai" => "chat",
        other => {
            return Err(Error::BadRequest(format!(
                "plugins of type '{other}' cannot be tested from the Admin"
            )))
        }
    };
    let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
        .map_err(|e| Error::string(&format!("invalid plugin manifest: {e}")))?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    if model.plugin_type == "email" {
        input = email_test_message(ctx, &input).await?;
    } else if model.plugin_type == "ai" {
        input = ai_test_message()?;
    }
    let egress = egress(ctx, &model, &manifest, storage_allowed_hosts(&manifest, &config)).await?;
    input
        .as_object_mut()
        .ok_or_else(|| Error::BadRequest("test input must be a JSON object".to_string()))?
        .insert("config".to_string(), config);

    let started = std::time::Instant::now();
    let outcome = wasm_host::call_extism_json(
        plugins_base_path(ctx).join(&model.slug).join("plugin.wasm"),
        egress,
        function.to_string(),
        input,
    )
    .await;
    // An e-mail plugin answers `{ "ok": false, "error": "..." }` instead of failing the call.
    // An `ai` plugin answers `{ "error": "..." }` when the provider refuses or fails the request.
    let outcome = outcome.and_then(|value| {
        if model.plugin_type == "email" && value.get("ok").and_then(Value::as_bool) != Some(true) {
            let reason = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the plugin did not confirm the delivery");
            Err(Error::BadRequest(reason.to_string()))
        } else if model.plugin_type == "ai" {
            let parsed = crate::services::ai::parse_chat_output(value)?;
            serde_json::to_value(parsed)
                .map_err(|e| Error::string(&format!("failed to serialize ai output: {e}")))
        } else {
            Ok(value)
        }
    });
    let duration_ms = started.elapsed().as_millis();
    let (output, error) = match outcome {
        Ok(value) => (Some(value), None),
        Err(err) => (None, Some(err.to_string())),
    };

    Ok(PluginTestResult {
        ok: error.is_none(),
        function: function.to_string(),
        duration_ms,
        output,
        error,
    })
}

/// Minimal prompt sent when testing an `ai` plugin from the Admin.
fn ai_test_message() -> Result<Value> {
    serde_json::to_value(AiChatInput {
        config: Value::Null,
        system: String::new(),
        messages: vec![AiMessage {
            role: AiRole::User,
            content: "Reply with the word ok".to_string(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            provider_data: None,
        }],
        tools: Vec::new(),
        // Models that think first need room before the answer.
        max_tokens: 1024,
    })
    .map_err(|e| Error::string(&format!("failed to serialize ai test input: {e}")))
}

/// The message of the e-mail test: to `input.to`, from the store's sender (a plugin may have its own).
async fn email_test_message(ctx: &AppContext, input: &Value) -> Result<Value> {
    let to = input
        .get("to")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| v.contains('@'))
        .ok_or_else(|| Error::BadRequest("'to' must be an e-mail address".to_string()))?;
    let store = crate::services::store_settings::get_settings(ctx).await?;
    let sender = crate::services::mail::load_settings(&ctx.db).await?;
    let now = chrono::Utc::now();
    let subject = format!("Test e-mail · {}", store.store_name);
    let text = "This is a test message. If you can read it, the plugin can send e-mail.";
    let branding = crate::services::email_render::branding(ctx).await?;
    Ok(serde_json::json!({
        "to": to,
        "html": crate::services::email_render::html(&branding, &subject, text, None),
        "subject": subject,
        "text": text,
        "from_email": sender.as_ref().and_then(|s| s.from_email.clone()),
        "from_name": sender.as_ref().and_then(|s| s.from_name.clone()),
        "amz_date": now.format("%Y%m%dT%H%M%SZ").to_string(),
        "date_stamp": now.format("%Y%m%d").to_string(),
    }))
}

fn require_complete(missing: &[String]) -> Result<()> {
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::BadRequest(format!(
        "fill the required settings first: {}",
        missing.join(", ")
    )))
}

pub async fn toggle_plugin(
    ctx: &AppContext,
    slug: &str,
    is_active: bool,
    actor: &AuditActor,
) -> Result<PluginView> {
    let model = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    if is_active {
        let view = to_plugin_view(model.clone())?;
        require_complete(&view.missing_config)?;
    }

    // Ligar é a aprovação dos hosts que o manifest instalado pede.
    if is_active {
        let manifest = parse_manifest(model.manifest.clone())?;
        outbound::approve_hosts(&ctx.db, model.id, &manifest.permissions).await?;
    }

    let was_active = model.is_active;
    let mut active: plugins_model::ActiveModel = model.into();
    active.is_active = Set(is_active);
    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    if was_active != updated.is_active {
        audit::record(
            &ctx.db,
            actor,
            "plugin.toggle",
            "plugin",
            updated.slug.clone(),
            json!({
                "is_active": { "before": was_active, "after": updated.is_active },
            }),
        )
        .await?;
    }

    to_plugin_view(updated)
}

pub async fn update_plugin_config(
    ctx: &AppContext,
    slug: &str,
    config: Value,
    actor: &AuditActor,
) -> Result<PluginView> {
    if !config.is_object() {
        return Err(Error::BadRequest(
            "plugin config must be a JSON object".to_string(),
        ));
    }

    let model = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
        .map_err(|e| Error::string(&format!("invalid plugin manifest: {e}")))?;
    let saved = crypto::decrypt_config(&model.config_encrypted)?;
    let config = manifest.restore_secrets(config, &saved);
    if model.is_active {
        require_complete(&manifest.missing_required(&config))?;
    }
    let encrypted = crypto::encrypt_config(&config)?;

    let mut active: plugins_model::ActiveModel = model.into();
    active.config_encrypted = Set(encrypted);
    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    // Nunca armazena segredos de plugins no audit_logs; apenas nomes dos campos alterados (segredos viram [REDACTED]).
    let diff = audit::diff_plugin_config(&manifest, &saved, &config);
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        audit::record(
            &ctx.db,
            actor,
            "plugin.config_update",
            "plugin",
            updated.slug.clone(),
            diff,
        )
        .await?;
    }

    to_plugin_view(updated)
}

pub async fn delete_plugin(ctx: &AppContext, slug: &str, actor: &AuditActor) -> Result<()> {
    let model = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before_meta = json!({
        "name": model.name,
        "version": model.version,
        "plugin_type": model.plugin_type,
        "is_active": model.is_active,
    });

    plugins_model::Entity::delete_by_id(model.id)
        .exec(&ctx.db)
        .await?;

    let plugin_dir = plugins_base_path(ctx).join(slug);
    let _ = tokio::fs::remove_dir_all(plugin_dir).await;

    let changes = audit::diff_objects(&before_meta, &json!({}));
    audit::record(&ctx.db, actor, "plugin.delete", "plugin", slug, changes).await?;

    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicCardTokenForm {
    pub provider: String,
    pub public_key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicPaymentMethod {
    pub slug: String,
    pub name: String,
    pub is_native: bool,
    /// The ways to pay this plugin offers (`pix`, `boleto`, `credit_card`); empty when it has one.
    pub methods: Vec<String>,
    /// The checkout must ask for the payer's name and CPF or CNPJ.
    pub requires_document: bool,
    /// The checkout must show the card form when the customer picks `credit_card`.
    pub card_form: bool,
    /// The card fields come from this gateway's script, opened with its public key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_token_form: Option<PublicCardTokenForm>,
    /// The plugin splits card charges into installments (`supports_installments` in the manifest).
    pub supports_installments: bool,
}

pub(crate) fn mock_payments_enabled() -> bool {
    let is_prod = std::env::var("LOCO_ENV")
        .map(|v| v.eq_ignore_ascii_case("production"))
        .unwrap_or(false);
    if !is_prod {
        return true;
    }
    std::env::var("ENABLE_MOCK_PAYMENTS")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false)
}

/// Lista todos os métodos de pagamento ativos (nativo `pix-mock` + plugins Wasm `payment`).
pub async fn list_active_payment_methods(ctx: &AppContext) -> Result<Vec<PublicPaymentMethod>> {
    // The store setting asks for the document with any way to pay.
    let store_wants_document = crate::services::store_settings::get_settings(ctx)
        .await?
        .require_customer_document;
    let mut methods = Vec::new();
    if mock_payments_enabled() {
        methods.push(PublicPaymentMethod {
            slug: "pix-mock".to_string(),
            name: "Pix (Mock)".to_string(),
            is_native: true,
            methods: Vec::new(),
            requires_document: store_wants_document,
            card_form: false,
            card_token_form: None,
            supports_installments: false,
        });
    }

    let active_plugins = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("payment"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .order_by_asc(plugins_model::Column::Name)
        .all(&ctx.db)
        .await?;

    for p in active_plugins {
        let manifest: Option<PluginManifest> = serde_json::from_value(p.manifest.clone()).ok();
        let card_form = match &manifest {
            Some(m) if m.card_form.is_some() => {
                m.card_form_enabled(&crypto::decrypt_config(&p.config_encrypted)?)
            }
            _ => false,
        };
        let card_token_form = match &manifest {
            Some(m) if m.card_token_form.is_some() => m
                .card_token_public_key(&crypto::decrypt_config(&p.config_encrypted)?)
                .map(|(provider, public_key)| PublicCardTokenForm { provider, public_key }),
            _ => None,
        };
        methods.push(PublicPaymentMethod {
            card_token_form,
            slug: p.slug,
            name: p.name,
            is_native: false,
            methods: manifest.as_ref().map(|m| m.payment_methods.clone()).unwrap_or_default(),
            supports_installments: manifest.as_ref().is_some_and(PluginManifest::offers_installments),
            requires_document: store_wants_document || manifest.is_some_and(|m| m.requires_document),
            card_form,
        });
    }

    Ok(methods)
}

/// What the checkout must ask for before this payment plugin can charge.
pub struct PaymentRequirements {
    /// The ways to pay the plugin offers.
    pub methods: Vec<String>,
    /// The payer's CPF or CNPJ.
    pub requires_document: bool,
    /// The card typed in the checkout (see `card_form` in the manifest), with the plugin's current settings.
    pub card_form: bool,
    /// The plugin takes a token made by the gateway's own card fields.
    pub card_token_form: bool,
    /// The plugin wants the delivery address.
    pub requires_address: bool,
    /// The plugin splits card charges into installments.
    pub supports_installments: bool,
}

/// Whether any of the payment plugins (`is_active`, manifest) can split a card charge. An inactive
/// plugin, one that does not declare it and a store with no plugin all answer no.
pub fn any_offers_installments<'a>(plugins: impl IntoIterator<Item = (bool, &'a PluginManifest)>) -> bool {
    plugins.into_iter().any(|(active, m)| active && m.offers_installments())
}

/// Whether the store has an active payment plugin that can split a card charge. Only then the core
/// offers card installments.
pub async fn installments_supported(ctx: &AppContext) -> Result<bool> {
    let plugins = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("payment"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .all(&ctx.db)
        .await?;
    let manifests: Vec<PluginManifest> = plugins
        .into_iter()
        .filter_map(|p| serde_json::from_value(p.manifest).ok())
        .collect();
    Ok(any_offers_installments(manifests.iter().map(|m| (true, m))))
}

/// The native mock needs nothing.
pub async fn payment_requirements(ctx: &AppContext, slug: &str) -> Result<PaymentRequirements> {
    let Some(model) = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .filter(plugins_model::Column::PluginType.eq("payment"))
        .one(&ctx.db)
        .await?
    else {
        return Ok(PaymentRequirements {
            methods: Vec::new(),
            requires_document: false,
            card_form: false,
            card_token_form: false,
            requires_address: false,
            supports_installments: false,
        });
    };
    let manifest: PluginManifest = serde_json::from_value(model.manifest)
        .map_err(|e| Error::string(&format!("invalid plugin manifest: {e}")))?;
    let card_form = manifest.card_form.is_some()
        && manifest.card_form_enabled(&crypto::decrypt_config(&model.config_encrypted)?);
    let supports_installments = manifest.offers_installments();
    let card_token_form = manifest.card_token_form.is_some();
    let requires_address = manifest.requires_address;
    Ok(PaymentRequirements {
        methods: manifest.payment_methods,
        requires_document: manifest.requires_document,
        card_form,
        card_token_form,
        requires_address,
        supports_installments,
    })
}

/// Resolve um `PaymentProvider` pelo slug (nativo `pix-mock` ou plugin Extism/Wasm ativo)
/// retornando o provider, o slug canônico e a configuração descriptografada.
pub async fn resolve_payment_provider(
    ctx: &AppContext,
    slug: &str,
) -> Result<(Box<dyn PaymentProvider>, String, Value)> {
    if slug == "pix-mock" {
        if !mock_payments_enabled() {
            return Err(Error::BadRequest(
                "pix-mock is disabled in production (set ENABLE_MOCK_PAYMENTS=true only for staging)"
                    .to_string(),
            ));
        }
        return Ok((Box::new(PixMockProvider), "pix-mock".to_string(), json!({})));
    }

    let model = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .filter(plugins_model::Column::PluginType.eq("payment"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| {
            Error::BadRequest(format!(
                "active payment plugin '{slug}' not found"
            ))
        })?;

    let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
        .map_err(|e| Error::string(&format!("invalid plugin manifest: {e}")))?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let wasm_path = plugins_base_path(ctx).join(&model.slug).join("plugin.wasm");

    let egress = egress(ctx, &model, &manifest, manifest.permissions.clone()).await?;
    let provider = ExtismPaymentProvider {
        slug: model.slug.clone(),
        wasm_path,
        egress,
    };

    Ok((Box::new(provider), model.slug, config))
}

/// Prefere o CEP de origem configurado na loja; só cai para o enviado pelo cliente se não houver configuração.
pub fn resolve_origin_zip(
    store_origin_zip: Option<&str>,
    client_origin_zip: Option<&str>,
) -> Option<String> {
    store_origin_zip
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .or_else(|| client_origin_zip.map(str::trim).filter(|z| !z.is_empty()))
        .map(str::to_string)
}

async fn run_shipping_plugins(
    ctx: &AppContext,
    active_shipping: Vec<plugins_model::Model>,
    origin_zip: &str,
    dest_zip: &str,
    items: Vec<ShippingItem>,
) -> Result<Vec<PluginShippingQuote>> {
    let mut quotes = Vec::new();
    for model in active_shipping {
        let result = quote_one_shipping_plugin(ctx, &model, origin_zip, dest_zip, &items).await;
        let (rates, message) = match result {
            Ok(rates) => (rates, None),
            Err(e) => {
                // Only the plugin slug and the error go to the log: no config, no zip, no items.
                tracing::warn!(plugin = %model.slug, error = %e, "shipping plugin failed");
                (Vec::new(), Some(SHIPPING_UNAVAILABLE_MESSAGE.to_string()))
            }
        };
        quotes.push(PluginShippingQuote {
            plugin_slug: model.slug,
            plugin_name: model.name,
            rates,
            message,
        });
    }

    Ok(quotes)
}

async fn quote_one_shipping_plugin(
    ctx: &AppContext,
    model: &plugins_model::Model,
    origin_zip: &str,
    dest_zip: &str,
    items: &[ShippingItem],
) -> Result<Vec<ShippingRate>> {
    let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
        .map_err(|e| Error::string(&format!("invalid plugin manifest: {e}")))?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let wasm_path = plugins_base_path(ctx).join(&model.slug).join("plugin.wasm");

    let provider = ExtismShippingProvider {
        slug: model.slug.clone(),
        wasm_path,
        egress: egress(ctx, model, &manifest, manifest.permissions.clone()).await?,
    };

    provider
        .calculate_rates(
            origin_zip.to_string(),
            dest_zip.to_string(),
            items.to_vec(),
            config,
        )
        .await
}

/// Indica se existe ao menos um plugin de frete ativo.
pub async fn has_active_shipping_plugins(ctx: &AppContext) -> Result<bool> {
    let active = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("shipping"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .one(&ctx.db)
        .await?;
    Ok(active.is_some())
}

/// Executa todos os plugins ativos do tipo `shipping` via Extism/Wasm.
/// Prefere o CEP de origem configurado em `store_settings` sobre o `origin_zip` enviado pelo cliente.
pub async fn calculate_shipping_rates(
    ctx: &AppContext,
    input: ShippingRatesInput,
) -> Result<Vec<PluginShippingQuote>> {
    let active_shipping = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("shipping"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .all(&ctx.db)
        .await?;

    if active_shipping.is_empty() || input.items.is_empty() {
        return Ok(vec![]);
    }

    // A cart may still refer to a SKU that was converted to an affiliate listing.
    let skus: HashSet<_> = input.items.iter().map(|item| item.sku.trim().to_uppercase()).collect();
    let affiliate_skus: HashSet<String> = product_variants::Entity::find()
        .inner_join(products::Entity)
        .filter(products::Column::ProductType.eq(AFFILIATE_PRODUCT_TYPE))
        .filter(product_variants::Column::Sku.is_in(skus))
        .select_only()
        .column(product_variants::Column::Sku)
        .into_tuple()
        .all(&ctx.db)
        .await?
        .into_iter()
        .collect();
    let items: Vec<_> = input.items.into_iter()
        .filter(|item| !affiliate_skus.contains(&item.sku.trim().to_uppercase()))
        .collect();
    if items.is_empty() {
        return Ok(vec![]);
    }

    let settings = store_settings::get_settings(ctx).await?;
    let origin_zip = resolve_origin_zip(
        settings.shipping_origin_zip.as_deref(),
        input.origin_zip.as_deref(),
    )
    .ok_or_else(|| {
        Error::BadRequest("shipping origin postal code is not configured".to_string())
    })?;

    run_shipping_plugins(ctx, active_shipping, &origin_zip, &input.dest_zip, items).await
}

/// Recalcula cotações de frete no checkout usando exclusivamente o CEP de origem salvo na loja.
pub async fn calculate_shipping_rates_for_checkout(
    ctx: &AppContext,
    dest_zip: &str,
    items: Vec<ShippingItem>,
) -> Result<(bool, Vec<PluginShippingQuote>)> {
    let active_shipping = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("shipping"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .all(&ctx.db)
        .await?;

    if active_shipping.is_empty() {
        return Ok((false, vec![]));
    }

    let settings = store_settings::get_settings(ctx).await?;
    let origin_zip = settings
        .shipping_origin_zip
        .as_deref()
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .ok_or_else(|| {
            Error::BadRequest("store shipping_origin_zip is not configured".to_string())
        })?;

    let quotes = run_shipping_plugins(ctx, active_shipping, origin_zip, dest_zip, items).await?;
    Ok((true, quotes))
}

/// Busca um endereço no plugin `address` ativo mais recente.
pub async fn lookup_address(ctx: &AppContext, zip: &str) -> Result<AddressLookup> {
    let zip = zip.trim();
    let valid = !zip.is_empty()
        && zip.len() <= 16
        && zip
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ');
    if !valid {
        return Err(Error::BadRequest("invalid postal code".to_string()));
    }

    let model = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("address"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .order_by_desc(plugins_model::Column::UpdatedAt)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
        .map_err(|e| Error::string(&format!("invalid address plugin manifest: {e}")))?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let wasm_path = plugins_base_path(ctx).join(&model.slug).join("plugin.wasm");

    // Rota pública: o detalhe da falha fica no log, não na resposta.
    let egress = egress(ctx, &model, &manifest, manifest.permissions.clone()).await?;
    wasm_host::lookup_address(wasm_path, egress, zip.to_string(), config)
        .await
        .map_err(|e| {
            tracing::warn!(plugin = %model.slug, error = %e, "address lookup failed");
            Error::BadRequest("address lookup failed".to_string())
        })?
        .ok_or_else(|| Error::NotFound)
}

/// The `ai` plugin that answers chat requests, if one is active.
pub async fn active_ai_plugin(ctx: &AppContext) -> Result<Option<plugins_model::Model>> {
    Ok(plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("ai"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .order_by_desc(plugins_model::Column::UpdatedAt)
        .one(&ctx.db)
        .await?)
}

/// The `email` plugin that delivers the store's messages, if one is active.
pub async fn active_email_plugin(ctx: &AppContext) -> Result<Option<plugins_model::Model>> {
    Ok(plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("email"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .order_by_desc(plugins_model::Column::UpdatedAt)
        .one(&ctx.db)
        .await?)
}

/// Calls `send_email`. The saved settings go in `config`.
pub async fn send_with_email_plugin(
    ctx: &AppContext,
    model: &plugins_model::Model,
    mut message: Value,
) -> Result<()> {
    let manifest = parse_manifest(model.manifest.clone())?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let egress = egress(ctx, model, &manifest, storage_allowed_hosts(&manifest, &config)).await?;
    message["config"] = config;
    // A plugin has no clock, and a signed request (Amazon SES) needs the time.
    let now = chrono::Utc::now();
    message["amz_date"] = Value::String(now.format("%Y%m%dT%H%M%SZ").to_string());
    message["date_stamp"] = Value::String(now.format("%Y%m%d").to_string());
    let output = wasm_host::call_extism_json(
        plugins_base_path(ctx).join(&model.slug).join("plugin.wasm"),
        egress,
        "send_email".to_string(),
        message,
    )
    .await?;
    if output.get("ok").and_then(Value::as_bool) != Some(true) {
        let reason = output
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("the plugin did not confirm the delivery");
        return Err(Error::BadRequest(format!("e-mail not sent: {reason}")));
    }
    Ok(())
}

fn extract_host_from_url(url: &str) -> Option<String> {
    let without_scheme = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))?;
    let host_port = without_scheme.split('/').next()?;
    let host = host_port.split(':').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

pub(crate) fn storage_allowed_hosts(manifest: &PluginManifest, config: &Value) -> Vec<String> {
    let mut hosts = manifest.permissions.clone();
    if let Some(endpoint) = config.get("endpoint").and_then(|v| v.as_str()) {
        if let Some(host) = extract_host_from_url(endpoint) {
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
    }
    hosts
}

/// Resolve o `StorageProvider` ativo: se houver plugin Wasm do tipo `storage` ativo,
/// usa ele (ex.: `s3-storage`); caso contrário faz fallback automático para `local-storage`.
pub async fn resolve_active_storage_provider(
    ctx: &AppContext,
) -> Result<(Box<dyn StorageProvider>, String, Value)> {
    let active = plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("storage"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .order_by_desc(plugins_model::Column::UpdatedAt)
        .one(&ctx.db)
        .await?;

    if let Some(model) = active {
        let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
            .map_err(|e| Error::string(&format!("invalid storage plugin manifest: {e}")))?;
        let config = crypto::decrypt_config(&model.config_encrypted)?;
        let wasm_path = plugins_base_path(ctx).join(&model.slug).join("plugin.wasm");
        let allowed_hosts = storage_allowed_hosts(&manifest, &config);

        let egress = egress(ctx, &model, &manifest, allowed_hosts).await?;
        return Ok((
            Box::new(ExtismStorageProvider {
                slug: model.slug.clone(),
                wasm_path,
                egress,
            }),
            model.slug,
            config,
        ));
    }

    Ok((
        Box::new(LocalStorageProvider {
            base_path: storage::media_dir(ctx),
        }),
        "local-storage".to_string(),
        json!({}),
    ))
}

/// Resolve um `StorageProvider` específico pelo slug (usado ao deletar mídias antigas).
pub async fn resolve_storage_provider_by_slug(
    ctx: &AppContext,
    slug: &str,
) -> Result<(Box<dyn StorageProvider>, Value)> {
    if slug == "local-storage" {
        return Ok((
            Box::new(LocalStorageProvider {
                base_path: storage::media_dir(ctx),
            }),
            json!({}),
        ));
    }

    let model = plugins_model::Entity::find()
        .filter(plugins_model::Column::Slug.eq(slug))
        .filter(plugins_model::Column::PluginType.eq("storage"))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::BadRequest(format!("storage plugin '{slug}' not found")))?;

    let manifest: PluginManifest = serde_json::from_value(model.manifest.clone())
        .map_err(|e| Error::string(&format!("invalid storage plugin manifest: {e}")))?;
    let config = crypto::decrypt_config(&model.config_encrypted)?;
    let wasm_path = plugins_base_path(ctx).join(&model.slug).join("plugin.wasm");
    let allowed_hosts = storage_allowed_hosts(&manifest, &config);

    let egress = egress(ctx, &model, &manifest, allowed_hosts).await?;
    Ok((
        Box::new(ExtismStorageProvider {
            slug: model.slug,
            wasm_path,
            egress,
        }),
        config,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payment(supports: bool, methods: Value) -> PluginManifest {
        serde_json::from_value(json!({
            "slug": "gw", "name": "Gateway", "version": "1", "type": "payment",
            "payment_methods": methods, "supports_installments": supports
        }))
        .unwrap()
    }

    #[test]
    fn installments_need_an_active_payment_plugin_that_declares_them() {
        let with = payment(true, json!(["pix", "credit_card"]));
        let without = payment(false, json!(["pix", "credit_card"]));
        // no payment plugin
        assert!(!any_offers_installments(Vec::<(bool, &PluginManifest)>::new()));
        // plugin off
        assert!(!any_offers_installments([(false, &with)]));
        // plugin without the flag (an older plugin)
        assert!(!any_offers_installments([(true, &without)]));
        // plugin with it
        assert!(any_offers_installments([(true, &with)]));
        // one plugin that declares it is enough, even next to one that does not
        assert!(any_offers_installments([(true, &without), (true, &with)]));
        // declaring it without taking cards does not count
        assert!(!any_offers_installments([(true, &payment(true, json!(["pix"])))]));
    }
}
