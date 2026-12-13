//! Atualização segura dos dados de um plugin. Quando uma versão muda o formato dos dados
//! (`data_version`), o núcleo guarda uma cópia, deixa o plugin migrar e, se a migração falhar,
//! devolve os dados e os arquivos da versão anterior. Voltar para um formato mais antigo só
//! acontece com confirmação, porque troca os dados atuais pela cópia.

use loco_rs::prelude::*;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement, TransactionTrait};
use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::plugins as plugins_model,
    plugins::{
        crypto, manager::{self, PluginView},
        manifest::PluginManifest,
        versions, wasm_host,
    },
    services::audit::{self, AuditActor},
};

/// Mudança do formato dos dados que uma instalação ou volta de versão provoca.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DataChange {
    pub from: i32,
    pub to: i32,
}

impl DataChange {
    pub fn is_upgrade(&self) -> bool {
        self.to > self.from
    }
}

fn stmt(sql: &str, values: Vec<sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, sql, values)
}

pub async fn current_version(db: &DatabaseConnection, plugin_id: Uuid) -> Result<i32> {
    let row = db
        .query_one_raw(stmt(
            "SELECT data_version FROM plugins WHERE id = $1",
            vec![plugin_id.into()],
        ))
        .await?
        .ok_or_else(|| Error::NotFound)?;
    Ok(row.try_get("", "data_version")?)
}

pub async fn set_version(db: &DatabaseConnection, plugin_id: Uuid, version: i32) -> Result<()> {
    db.execute_raw(stmt(
        "UPDATE plugins SET data_version = $2 WHERE id = $1",
        vec![plugin_id.into(), version.into()],
    ))
    .await?;
    Ok(())
}

/// Guarda os dados atuais do plugin como a cópia da sua versão de dados, trocando a que já havia
/// para essa versão. Ficam as 3 cópias mais recentes, então uma tentativa que falha não apaga o
/// caminho de volta para um formato mais antigo.
async fn snapshot(db: &DatabaseConnection, plugin_id: Uuid, data_version: i32) -> Result<()> {
    db.execute_raw(stmt(
        r#"
        INSERT INTO plugin_data_snapshots (plugin_id, data_version, rows, taken_at)
        SELECT $1, $2,
               COALESCE(jsonb_agg(jsonb_build_object(
                   'key', key, 'value', value, 'size_bytes', size_bytes, 'updated_at', updated_at)),
                   '[]'::jsonb),
               now()
        FROM plugin_data WHERE plugin_id = $1
        ON CONFLICT (plugin_id, data_version) DO UPDATE
            SET data_version = EXCLUDED.data_version, rows = EXCLUDED.rows, taken_at = EXCLUDED.taken_at
        "#,
        vec![plugin_id.into(), data_version.into()],
    ))
    .await?;
    db.execute_raw(stmt(
        r#"
        DELETE FROM plugin_data_snapshots
        WHERE plugin_id = $1 AND data_version NOT IN (
            SELECT data_version FROM plugin_data_snapshots
            WHERE plugin_id = $1 ORDER BY taken_at DESC LIMIT 3)
        "#,
        vec![plugin_id.into()],
    ))
    .await?;
    Ok(())
}

async fn has_snapshot(db: &DatabaseConnection, plugin_id: Uuid, data_version: i32) -> Result<bool> {
    Ok(db
        .query_one_raw(stmt(
            "SELECT 1 AS one FROM plugin_data_snapshots WHERE plugin_id = $1 AND data_version = $2",
            vec![plugin_id.into(), data_version.into()],
        ))
        .await?
        .is_some())
}

/// Troca os dados atuais pelos da cópia dessa versão de dados, numa transação.
async fn restore(db: &DatabaseConnection, plugin_id: Uuid, data_version: i32) -> Result<()> {
    let txn = db.begin().await?;
    txn.execute_raw(stmt(
        "DELETE FROM plugin_data WHERE plugin_id = $1",
        vec![plugin_id.into()],
    ))
    .await?;
    txn.execute_raw(stmt(
        r#"
        INSERT INTO plugin_data (plugin_id, key, value, size_bytes, updated_at)
        SELECT s.plugin_id, r->>'key', r->'value', (r->>'size_bytes')::int, (r->>'updated_at')::timestamptz
        FROM plugin_data_snapshots s, jsonb_array_elements(s.rows) r
        WHERE s.plugin_id = $1 AND s.data_version = $2
        "#,
        vec![plugin_id.into(), data_version.into()],
    ))
    .await?;
    txn.commit().await?;
    Ok(())
}

/// Chama `migrate` na versão nova. O plugin lê e grava só os próprios dados.
async fn run_migrate(
    ctx: &AppContext,
    before: &plugins_model::Model,
    plugin: &plugins_model::Model,
    next: &PluginManifest,
    change: DataChange,
) -> Result<()> {
    let quota_bytes = next.storage_quota_bytes();
    let access = wasm_host::HostAccess {
        db: ctx.db.clone(),
        plugin_id: plugin.id,
        slug: plugin.slug.clone(),
        quota_bytes,
        read_carts: false,
        read_orders: false,
        read_products: false,
        scope_customer: None,
    };
    let output = wasm_host::call_extism_json_with_host(
        manager::plugins_base_path(ctx).join(&plugin.slug).join("plugin.wasm"),
        manager::egress_before_approval(ctx, before, next, next.permissions.clone()).await?,
        "migrate".to_string(),
        json!({
            "from": change.from,
            "to": change.to,
            "config": crypto::decrypt_config(&plugin.config_encrypted)?,
        }),
        Some(access),
    )
    .await?;
    if output["ok"] == false {
        let reason = output["error"].as_str().unwrap_or("migrate returned ok: false");
        return Err(Error::BadRequest(reason.chars().take(300).collect()));
    }
    Ok(())
}

/// Coloca a versão nova em uso e leva os dados junto. Em instalação nova, ou quando a versão não
/// muda o formato dos dados, é o mesmo que `manager::apply_version`.
pub async fn apply_with_data(
    ctx: &AppContext,
    existing: Option<plugins_model::Model>,
    next: &PluginManifest,
    wasm: &[u8],
    config: Value,
    restore_data: bool,
    actor: &AuditActor,
) -> Result<PluginView> {
    let to = next.data_version as i32;
    let Some(before) = existing.clone() else {
        let view = manager::apply_version(ctx, None, next, wasm, config).await?;
        let plugin = manager::find_plugin(ctx, &view.slug).await?;
        set_version(&ctx.db, plugin.id, to).await?;
        return Ok(view);
    };
    let from = current_version(&ctx.db, before.id).await?;
    let change = DataChange { from, to };
    if from == to {
        return manager::apply_version(ctx, existing, next, wasm, config).await;
    }

    if !change.is_upgrade() {
        // Voltar para um formato mais antigo: só com a cópia feita antes da subida, e confirmado.
        if !has_snapshot(&ctx.db, before.id, to).await? {
            return Err(Error::BadRequest(format!(
                "data version {to} cannot be restored: there is no data copy from before version {from}"
            )));
        }
        if !restore_data {
            return Err(Error::BadRequest(format!(
                "data version changes from {from} back to {to}: changes made to the plugin's data since the update will be lost. Confirm to restore the earlier copy"
            )));
        }
        let view = manager::apply_version(ctx, existing, next, wasm, config).await?;
        restore(&ctx.db, before.id, to).await?;
        set_version(&ctx.db, before.id, to).await?;
        audit::record(
            &ctx.db,
            actor,
            "plugin.data_restore",
            "plugin",
            view.slug.clone(),
            json!({ "data_version": { "from": from, "to": to } }),
        )
        .await?;
        return Ok(view);
    }

    // Subida: cópia, arquivos novos, migração e, se falhar, volta tudo.
    snapshot(&ctx.db, before.id, from).await?;
    let version_was_known = versions::find(ctx, before.id, &next.version).await?.is_some();
    let view = manager::apply_version(ctx, existing, next, wasm, config).await?;
    let updated = manager::find_plugin(ctx, &view.slug).await?;
    match run_migrate(ctx, &before, &updated, next, change).await {
        Ok(()) => {
            set_version(&ctx.db, before.id, to).await?;
            audit::record(
                &ctx.db,
                actor,
                "plugin.data_migrate",
                "plugin",
                view.slug.clone(),
                json!({ "data_version": { "from": from, "to": to } }),
            )
            .await?;
            Ok(view)
        }
        Err(err) => {
            tracing::warn!(plugin = %before.slug, error = %err, "plugin data migration failed; rolling back");
            restore(&ctx.db, before.id, from).await?;
            set_version(&ctx.db, before.id, from).await?;
            revert_files(ctx, &before, &next.version, version_was_known).await?;
            audit::record(
                &ctx.db,
                actor,
                "plugin.data_migrate_failed",
                "plugin",
                before.slug.clone(),
                json!({ "data_version": { "from": from, "to": to }, "version": next.version }),
            )
            .await?;
            let reason = match &err {
                Error::BadRequest(m) => m.clone(),
                _ => "the migration could not run".to_string(),
            };
            Err(Error::BadRequest(format!(
                "update to {} was rolled back, nothing changed: {reason}",
                next.version
            )))
        }
    }
}

/// Devolve arquivos, linha e estado de ativação da versão que estava em uso.
async fn revert_files(
    ctx: &AppContext,
    before: &plugins_model::Model,
    failed_version: &str,
    version_was_known: bool,
) -> Result<()> {
    let manifest = manager::parse_manifest(before.manifest.clone())?;
    let wasm = versions::load_wasm(ctx, &before.slug, &before.version).await?;
    let config = crypto::decrypt_config(&before.config_encrypted)?;
    let current = manager::find_plugin(ctx, &before.slug).await?;
    manager::apply_version(ctx, Some(current), &manifest, &wasm, config).await?;
    ctx.db
        .execute_raw(stmt(
            "UPDATE plugins SET is_active = $2 WHERE id = $1",
            vec![before.id.into(), before.is_active.into()],
        ))
        .await?;
    if !version_was_known {
        versions::forget(ctx, before.id, &before.slug, failed_version).await?;
    }
    Ok(())
}

/// O que uma instalação ou volta de versão faria com os dados, para a tela de revisão.
pub async fn planned_change(
    db: &DatabaseConnection,
    existing: Option<&plugins_model::Model>,
    next: &PluginManifest,
) -> Result<Option<DataChange>> {
    let Some(model) = existing else { return Ok(None) };
    let from = current_version(db, model.id).await?;
    let to = next.data_version as i32;
    Ok((from != to).then_some(DataChange { from, to }))
}
