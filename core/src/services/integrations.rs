//! Plugins do tipo `integration`: recebem eventos de domínio, aceitam webhooks de entrada e rodam
//! tarefas agendadas. Eles não tocam no banco: devolvem ações de uma lista fechada, que o core
//! valida e executa. Só valem as ações que o manifest declarou e o lojista revisou.

use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{Duration, Utc};
use loco_rs::prelude::*;
use sea_orm::{
    ColumnTrait, DatabaseBackend, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, Statement, TransactionTrait,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::{
        domain_events, order_items, orders, plugin_jobs, plugin_schedules,
        plugins as plugins_model, product_variants, products, return_requests, shipments,
    },
    plugins::{
        crypto, manager,
        manifest::{IntegrationSpec, PluginManifest},
        wasm_host,
    },
    services::{
        after_sales::{self, ShipmentInput, UpdateReturnInput},
        audit::AuditActor,
        catalog, checkout,
        events::{self, EventSubscriber},
        invoices::{self, InvoiceInput},
    },
};

const MAX_ACTIONS: usize = 50;
const MAX_ATTEMPTS: i32 = 5;
const JOB_LIST: u64 = 50;

pub(crate) struct Integration {
    pub(crate) model: plugins_model::Model,
    pub(crate) manifest: PluginManifest,
    spec: IntegrationSpec,
}

fn as_integration(model: plugins_model::Model) -> Result<Integration> {
    let manifest = manager::parse_manifest(model.manifest.clone())?;
    let spec = manifest
        .integration
        .clone()
        .ok_or_else(|| Error::string("integration plugin without integration settings"))?;
    Ok(Integration {
        model,
        manifest,
        spec,
    })
}

pub(crate) async fn active<C: sea_orm::ConnectionTrait>(db: &C) -> Result<Vec<Integration>> {
    plugins_model::Entity::find()
        .filter(plugins_model::Column::PluginType.eq("integration"))
        .filter(plugins_model::Column::IsActive.eq(true))
        .all(db)
        .await?
        .into_iter()
        .map(as_integration)
        .collect()
}

pub async fn find_active(ctx: &AppContext, slug: &str) -> Result<Option<()>> {
    Ok(active(&ctx.db)
        .await?
        .iter()
        .any(|i| i.model.slug == slug)
        .then_some(()))
}

fn wants(spec: &IntegrationSpec, event_type: &str) -> bool {
    spec.events.iter().any(|e| e == "*" || e == event_type)
}

/// Enfileira um trabalho por plugin interessado, na mesma transação da distribuição dos eventos.
pub struct IntegrationSubscriber;

#[async_trait]
impl EventSubscriber for IntegrationSubscriber {
    fn kind(&self) -> &'static str {
        "integration_plugins"
    }

    async fn on_event(
        &self,
        txn: &DatabaseTransaction,
        event: &domain_events::Model,
    ) -> Result<u64> {
        let mut queued = 0;
        for plugin in active(txn).await? {
            if !wants(&plugin.spec, &event.event_type) {
                continue;
            }
            let now = Utc::now().fixed_offset();
            plugin_jobs::ActiveModel {
                id: Set(Uuid::new_v4()),
                plugin_slug: Set(plugin.model.slug),
                event_id: Set(event.id),
                event_type: Set(event.event_type.clone()),
                payload: Set(events::build_envelope(event)),
                status: Set("pending".to_string()),
                attempts: Set(0),
                next_attempt_at: Set(now),
                last_error: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
            }
            .insert(txn)
            .await?;
            queued += 1;
        }
        Ok(queued)
    }
}

/// The order behind an event, when it has one.
fn event_order_id(envelope: &Value) -> Option<Uuid> {
    let id = |value: &Value| value.as_str().and_then(|s| Uuid::parse_str(s).ok());
    if envelope["entity_type"] == "order" {
        id(&envelope["entity_id"])
    } else {
        id(&envelope["data"]["order_id"])
    }
}

/// O pedido por trás do evento, para plugins que declararam `order_details`.
async fn order_context(ctx: &AppContext, envelope: &Value) -> Result<Option<Value>> {
    let Some(order_id) = event_order_id(envelope) else {
        return Ok(None);
    };
    let Some(order) = orders::Entity::find_by_id(order_id).one(&ctx.db).await? else {
        return Ok(None);
    };
    let items = order_items::Entity::find()
        .filter(order_items::Column::OrderId.eq(order_id))
        .all(&ctx.db)
        .await?;
    let mut items = serde_json::to_value(items)?;
    events::sanitize_payload(&mut items);
    let sent = shipments::Entity::find()
        .filter(shipments::Column::OrderId.eq(order_id))
        .all(&ctx.db)
        .await?;
    Ok(Some(json!({
        "id": order.id,
        "order_number": order.order_number,
        "status": order.status,
        "total_cents": order.total_cents,
        "shipping_cents": order.shipping_cents,
        "customer_email": order.customer_email,
        "shipping_address": order.shipping_address,
        "payment_plugin_id": order.payment_plugin_id,
        "items": items,
        "shipments": sent,
    })))
}

#[derive(Debug, Default, Deserialize)]
struct PluginOutput {
    #[serde(default)]
    ok: Option<bool>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    actions: Vec<Value>,
    #[serde(default)]
    status: Option<u16>,
    #[serde(default)]
    response: Option<Value>,
    /// Something the owner should read, shown with the event in the plugin page.
    #[serde(default)]
    note: Option<String>,
}

const NOTE_CHARS: usize = 500;

/// A product as an ERP knows it. Money is in integer cents.
#[derive(Debug, Deserialize)]
struct ProductSync {
    sku: String,
    /// The product's name, used only to create it.
    title: Option<String>,
    /// Code the variants of one product share. It becomes the product's `external_id`.
    parent_sku: Option<String>,
    /// The variant's name ("M", "Blue"), used only to create it.
    variant_title: Option<String>,
    price_cents: Option<i64>,
    cost_cents: Option<i64>,
    ncm: Option<String>,
    gtin: Option<String>,
    weight_grams: Option<i32>,
    length_cm: Option<i32>,
    width_cm: Option<i32>,
    height_cm: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Action {
    UpsertShipment {
        order_id: Uuid,
        carrier: String,
        tracking_code: Option<String>,
        tracking_url: Option<String>,
        status: Option<String>,
        external_id: Option<String>,
    },
    UpdateReturn {
        return_id: Uuid,
        return_code: Option<String>,
        return_url: Option<String>,
        status: Option<String>,
    },
    SetOrderExternalId {
        order_id: Uuid,
        external_id: String,
    },
    SetVariantStock {
        sku: String,
        stock_quantity: i32,
    },
    UpsertProduct(ProductSync),
    RecordInvoice {
        order_id: Uuid,
        status: String,
        number: Option<String>,
        series: Option<String>,
        access_key: Option<String>,
        danfe_url: Option<String>,
        xml_url: Option<String>,
    },
}

impl Action {
    fn name(&self) -> &'static str {
        match self {
            Self::UpsertShipment { .. } => "upsert_shipment",
            Self::UpdateReturn { .. } => "update_return",
            Self::SetOrderExternalId { .. } => "set_order_external_id",
            Self::SetVariantStock { .. } => "set_variant_stock",
            Self::UpsertProduct(_) => "upsert_product",
            Self::RecordInvoice { .. } => "record_invoice",
        }
    }
}

fn parse_action(spec: &IntegrationSpec, raw: Value) -> Result<Action> {
    let action: Action = serde_json::from_value(raw)
        .map_err(|e| Error::BadRequest(format!("invalid action: {e}")))?;
    if !spec.actions.iter().any(|a| a == action.name()) {
        return Err(Error::BadRequest(format!(
            "action '{}' is not declared in the manifest",
            action.name()
        )));
    }
    Ok(action)
}

async fn run_action(ctx: &AppContext, action: Action, actor: &AuditActor) -> Result<()> {
    match action {
        Action::UpsertShipment {
            order_id,
            carrier,
            tracking_code,
            tracking_url,
            status,
            external_id,
        } => {
            // O mesmo envio é reconhecido pelo id externo ou pelo código de rastreio.
            let existing = shipments::Entity::find()
                .filter(shipments::Column::OrderId.eq(order_id))
                .all(&ctx.db)
                .await?
                .into_iter()
                .find(|s| {
                    (external_id.is_some() && s.external_id == external_id)
                        || (tracking_code.is_some() && s.tracking_code == tracking_code)
                })
                .map(|s| s.id);
            let input = ShipmentInput {
                carrier: Some(carrier),
                tracking_code,
                tracking_url,
                status,
                external_id,
            };
            after_sales::save_shipment(ctx, order_id, existing, input, actor).await?;
        }
        Action::UpdateReturn {
            return_id,
            return_code,
            return_url,
            status,
        } => {
            // Aprovar, recusar e repor estoque continuam sendo decisões da loja.
            if status.as_deref().is_some_and(|s| s != "received") {
                return Err(Error::BadRequest(
                    "plugins can only mark a return as received".to_string(),
                ));
            }
            let current = return_requests::Entity::find_by_id(return_id)
                .one(&ctx.db)
                .await?
                .ok_or_else(|| Error::NotFound)?;
            let input = UpdateReturnInput {
                status: status.filter(|s| *s != current.status),
                return_code,
                return_url,
                ..Default::default()
            };
            after_sales::update_return(ctx, return_id, input, actor).await?;
        }
        Action::SetOrderExternalId {
            order_id,
            external_id,
        } => {
            let input = serde_json::from_value(json!({ "external_id": external_id }))?;
            checkout::update_order(ctx, order_id, input, actor).await?;
        }
        Action::RecordInvoice {
            order_id,
            status,
            number,
            series,
            access_key,
            danfe_url,
            xml_url,
        } => {
            let input = InvoiceInput { status, number, series, access_key, danfe_url, xml_url };
            invoices::record(ctx, order_id, input, actor).await?;
        }
        Action::UpsertProduct(product) => upsert_product(ctx, product, actor).await?,
        Action::SetVariantStock {
            sku,
            stock_quantity,
        } => {
            if stock_quantity < 0 {
                return Err(Error::BadRequest("stock cannot be negative".to_string()));
            }
            let variant = product_variants::Entity::find()
                .filter(product_variants::Column::Sku.eq(sku.trim().to_uppercase()))
                .one(&ctx.db)
                .await?
                .ok_or_else(|| Error::BadRequest(format!("unknown sku '{sku}'")))?;
            if variant.stock_quantity != stock_quantity {
                let input = serde_json::from_value(
                    json!({ "stock_quantity": stock_quantity, "stock_reason": "integration" }),
                )?;
                catalog::update_variant(ctx, variant.product_id, variant.id, input, actor).await?;
            }
        }
    }
    Ok(())
}

/// A known SKU gets the ERP's price, cost, GTIN, weight and size, and its product the NCM; the
/// store's titles, description and status are left alone. An unknown SKU joins the product of its
/// `parent_sku`, or becomes a draft product, so no new product goes on sale without the owner
/// publishing it.
async fn upsert_product(ctx: &AppContext, sync: ProductSync, actor: &AuditActor) -> Result<()> {
    let sku = sync.sku.trim().to_uppercase();
    if sku.is_empty() {
        return Err(Error::BadRequest("sku cannot be empty".to_string()));
    }
    // A zero sent by mistake would give the product away.
    if sync.price_cents.is_some_and(|price| price <= 0) {
        return Err(Error::BadRequest("price_cents must be positive".to_string()));
    }
    let filled = |value: Option<String>| value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let (title, ncm, gtin) = (filled(sync.title), filled(sync.ncm), filled(sync.gtin));
    let parent = filled(sync.parent_sku).map(|p| p.to_uppercase());
    // ERPs send zero for a measure nobody filled in: it does not erase the one the store has.
    let size = [
        ("weight_grams", sync.weight_grams),
        ("length_cm", sync.length_cm),
        ("width_cm", sync.width_cm),
        ("height_cm", sync.height_cm),
    ]
    .map(|(key, value)| (key, value.filter(|v| *v > 0)));

    let existing = product_variants::Entity::find()
        .filter(product_variants::Column::Sku.eq(&sku))
        .one(&ctx.db)
        .await?;
    if let Some(variant) = existing {
        if let Some(ncm) = ncm {
            let product = products::Entity::find_by_id(variant.product_id)
                .one(&ctx.db)
                .await?
                .ok_or_else(|| Error::NotFound)?;
            if product.ncm.as_deref() != Some(ncm.as_str()) {
                let input = serde_json::from_value(json!({ "ncm": ncm }))?;
                catalog::update_product(ctx, product.id, input, actor).await?;
            }
        }
        let current = serde_json::to_value(&variant)?;
        let changes: serde_json::Map<String, Value> = [
            ("price_cents", sync.price_cents.map(Value::from)),
            ("cost_cents", sync.cost_cents.map(Value::from)),
            ("gtin", gtin.map(Value::from)),
        ]
        .into_iter()
        .chain(size.map(|(key, value)| (key, value.map(Value::from))))
        // A key that is absent is left alone; `null` would clear the cost.
        .filter_map(|(key, value)| Some((key.to_string(), value?)))
        .filter(|(key, value)| current.get(key) != Some(value))
        .collect();
        if !changes.is_empty() {
            let input = serde_json::from_value(Value::Object(changes))?;
            catalog::update_variant(ctx, variant.product_id, variant.id, input, actor).await?;
        }
        return Ok(());
    }

    let Some(price_cents) = sync.price_cents else {
        return Err(Error::BadRequest(format!(
            "unknown sku '{sku}': price_cents is needed to create it"
        )));
    };
    let mut variant = json!({
        "sku": sku,
        "title": filled(sync.variant_title).unwrap_or_else(|| "Default".to_string()),
        "price_cents": price_cents,
        "cost_cents": sync.cost_cents,
        "gtin": gtin,
    });
    for (key, value) in size {
        variant[key] = json!(value);
    }
    let input = serde_json::from_value(variant)?;

    if let Some(parent) = parent.as_deref() {
        if let Some(product_id) = parent_product(ctx, parent).await? {
            catalog::create_variant(ctx, product_id, input, actor).await?;
            return Ok(());
        }
    }
    let Some(title) = title else {
        return Err(Error::BadRequest(format!(
            "unknown sku '{sku}': title is needed to create its product"
        )));
    };
    // Two products may share a name: the SKU then tells their addresses apart.
    let slug = catalog::slugify(&title);
    let taken = products::Entity::find()
        .filter(products::Column::Slug.eq(&slug))
        .one(&ctx.db)
        .await?
        .is_some();
    let slug = taken.then(|| format!("{slug}-{sku}"));
    let product = serde_json::from_value(json!({
        "title": title, "slug": slug, "ncm": ncm, "external_id": parent, "status": "draft",
    }))?;
    let product = catalog::create_product(ctx, product, actor).await?;
    if let Err(err) = catalog::create_variant(ctx, product.id, input, actor).await {
        // A product without a variant cannot be sold and would block the next try.
        catalog::delete_product(ctx, product.id, actor).await?;
        return Err(err);
    }
    Ok(())
}

/// The product a parent code stands for: the one already created for it, or the one whose variant
/// carries it as SKU, which is how some ERPs register the parent.
async fn parent_product(ctx: &AppContext, parent: &str) -> Result<Option<Uuid>> {
    let by_code = products::Entity::find()
        .filter(products::Column::ExternalId.eq(parent))
        .one(&ctx.db)
        .await?;
    if let Some(product) = by_code {
        return Ok(Some(product.id));
    }
    let by_sku = product_variants::Entity::find()
        .filter(product_variants::Column::Sku.eq(parent))
        .one(&ctx.db)
        .await?;
    Ok(by_sku.map(|variant| variant.product_id))
}

/// Executa as ações uma a uma; devolve a lista das que falharam.
async fn apply(ctx: &AppContext, plugin: &Integration, actions: Vec<Value>) -> Vec<String> {
    let actor = AuditActor::plugin(&plugin.model.slug);
    let mut failures = Vec::new();
    if actions.len() > MAX_ACTIONS {
        failures.push(format!("only {MAX_ACTIONS} actions per call are executed"));
    }
    for raw in actions.into_iter().take(MAX_ACTIONS) {
        let outcome = match parse_action(&plugin.spec, raw) {
            Ok(action) => run_action(ctx, action, &actor).await,
            Err(err) => Err(err),
        };
        if let Err(err) = outcome {
            tracing::warn!(plugin = %plugin.model.slug, error = %err, "integration action refused");
            failures.push(err.to_string());
        }
    }
    failures
}

async fn call(
    ctx: &AppContext,
    plugin: &Integration,
    function: &str,
    mut input: Value,
) -> Result<PluginOutput> {
    input["config"] = crypto::decrypt_config(&plugin.model.config_encrypted)?;
    let quota_bytes = plugin.manifest.storage_quota_bytes();
    let read = plugin.manifest.read_resources();
    let storage = (quota_bytes.is_some() || !read.is_empty()).then(|| wasm_host::HostAccess {
        db: ctx.db.clone(),
        plugin_id: plugin.model.id,
        slug: plugin.model.slug.clone(),
        quota_bytes,
        read_carts: read.contains(&"carts"),
        read_orders: read.contains(&"orders"),
        read_products: read.contains(&"products"),
        scope_customer: None,
    });
    let output = wasm_host::call_extism_json_with_host(
        manager::plugins_base_path(ctx)
            .join(&plugin.model.slug)
            .join("plugin.wasm"),
        manager::egress(ctx, &plugin.model, &plugin.manifest, plugin.manifest.permissions.clone()).await?,
        function.to_string(),
        input,
        storage,
    )
    .await?;
    serde_json::from_value(output)
        .map_err(|e| Error::string(&format!("invalid {function} output: {e}")))
}

async fn run_job(ctx: &AppContext, job: &plugin_jobs::Model) -> Result<Vec<String>> {
    let plugin = active(&ctx.db)
        .await?
        .into_iter()
        .find(|i| i.model.slug == job.plugin_slug)
        .ok_or_else(|| Error::string("plugin is not active"))?;
    let mut input = json!({ "event": job.payload });
    if plugin.spec.order_details {
        if let Some(order) = order_context(ctx, &job.payload).await? {
            input["order"] = order;
        }
    }
    if plugin.spec.invoice_data {
        if let Some(order_id) = event_order_id(&job.payload) {
            if let Some(data) = invoices::order_data(ctx, order_id).await? {
                input["invoice_data"] = data;
            }
        }
    }
    let output = call(ctx, &plugin, "on_event", input).await?;
    if output.ok == Some(false) {
        return Err(Error::string(
            output
                .error
                .as_deref()
                .unwrap_or("plugin reported a failure"),
        ));
    }
    let mut lines = apply(ctx, &plugin, output.actions).await;
    if let Some(note) = output.note.filter(|n| !n.trim().is_empty()) {
        lines.insert(0, note.trim().chars().take(NOTE_CHARS).collect());
    }
    Ok(lines)
}

/// Pega um lote de trabalhos vencidos, empurrando o próximo horário para que outro processo não os
/// repita enquanto rodam.
async fn claim(ctx: &AppContext, batch: i64) -> Result<Vec<plugin_jobs::Model>> {
    let txn = ctx.db.begin().await?;
    let statement = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        r#"
        SELECT * FROM plugin_jobs
        WHERE status = 'pending' AND next_attempt_at <= now()
        ORDER BY created_at ASC
        LIMIT $1
        FOR UPDATE SKIP LOCKED
        "#,
        vec![batch.max(1).into()],
    );
    let jobs = plugin_jobs::Entity::find()
        .from_raw_sql(statement)
        .all(&txn)
        .await?;
    let lease = (Utc::now() + Duration::minutes(10)).fixed_offset();
    for job in &jobs {
        let mut active: plugin_jobs::ActiveModel = job.clone().into();
        active.next_attempt_at = Set(lease);
        active.update(&txn).await?;
    }
    txn.commit().await?;
    Ok(jobs)
}

/// A entrega é "ao menos uma vez": plugins devem tolerar o mesmo evento repetido.
pub async fn process_jobs(ctx: &AppContext, batch: i64) -> Result<u64> {
    let jobs = claim(ctx, batch).await?;
    let count = jobs.len() as u64;
    for job in jobs {
        let outcome = run_job(ctx, &job).await;
        let attempts = job.attempts + 1;
        let mut active: plugin_jobs::ActiveModel = job.into();
        active.attempts = Set(attempts);
        active.updated_at = Set(Utc::now().fixed_offset());
        match outcome {
            Ok(refused) => {
                active.status = Set("done".to_string());
                active.payload = Set(json!({}));
                active.last_error = Set((!refused.is_empty()).then(|| refused.join("; ")));
            }
            Err(err) => {
                active.last_error = Set(Some(err.to_string()));
                if attempts >= MAX_ATTEMPTS {
                    active.status = Set("failed".to_string());
                    active.payload = Set(json!({}));
                } else {
                    let wait = Duration::minutes(1 << attempts.min(6));
                    active.next_attempt_at = Set((Utc::now() + wait).fixed_offset());
                }
            }
        }
        active.update(&ctx.db).await?;
    }
    Ok(count)
}

/// Marca a execução antes de chamar o plugin, para um erro não virar repetição contínua.
async fn take_turn(
    ctx: &AppContext,
    slug: &str,
    every_minutes: u32,
) -> Result<Option<Option<chrono::DateTime<chrono::FixedOffset>>>> {
    let now = Utc::now().fixed_offset();
    let txn = ctx.db.begin().await?;
    let row = plugin_schedules::Entity::find_by_id(slug.to_string())
        .lock_exclusive()
        .one(&txn)
        .await?;
    let previous = row.as_ref().map(|r| r.last_run_at);
    if previous.is_some_and(|last| now - last < Duration::minutes(i64::from(every_minutes))) {
        return Ok(None);
    }
    let model = plugin_schedules::ActiveModel {
        plugin_slug: Set(slug.to_string()),
        last_run_at: Set(now),
    };
    if row.is_some() {
        model.update(&txn).await?;
    } else {
        model.insert(&txn).await?;
    }
    txn.commit().await?;
    Ok(Some(previous))
}

pub async fn run_schedules(ctx: &AppContext) -> Result<()> {
    for plugin in active(&ctx.db).await? {
        let Some(every) = plugin.spec.schedule_minutes else {
            continue;
        };
        let Some(previous) = take_turn(ctx, &plugin.model.slug, every).await? else {
            continue;
        };
        let input = json!({ "now": Utc::now().to_rfc3339(), "last_run_at": previous });
        match call(ctx, &plugin, "on_schedule", input).await {
            Ok(output) => {
                apply(ctx, &plugin, output.actions).await;
            }
            Err(err) => {
                tracing::error!(plugin = %plugin.model.slug, error = %err, "scheduled task failed");
            }
        }
    }
    Ok(())
}

/// Webhook de entrada. O plugin é responsável por conferir a assinatura do remetente.
pub async fn handle_webhook(
    ctx: &AppContext,
    slug: &str,
    headers: HashMap<String, String>,
    query: HashMap<String, String>,
    body: &[u8],
) -> Result<(u16, Value)> {
    let plugin = active(&ctx.db)
        .await?
        .into_iter()
        .find(|i| i.model.slug == slug && i.spec.webhooks)
        .ok_or_else(|| Error::NotFound)?;
    let input = json!({
        "method": "POST",
        "headers": headers,
        "query": query,
        "body": String::from_utf8_lossy(body),
    });
    let output = call(ctx, &plugin, "on_webhook", input).await?;
    let status = output
        .status
        .filter(|s| (200..500).contains(s))
        .unwrap_or(200);
    // Um webhook recusado pelo plugin não executa nada.
    if output.ok == Some(false) {
        let status = if status < 400 { 400 } else { status };
        return Ok((status, json!({ "processed": false })));
    }
    let refused = apply(ctx, &plugin, output.actions).await;
    Ok((
        status,
        output
            .response
            .unwrap_or_else(|| json!({ "processed": true, "refused_actions": refused.len() })),
    ))
}

/// The browser coming back from an OAuth authorization. Only plugins that declared
/// `oauth_callback` answer `GET`, and nothing they return runs as an action: the request comes
/// from a browser, and the plugin must check `state` itself.
pub async fn handle_oauth_callback(
    ctx: &AppContext,
    slug: &str,
    query: HashMap<String, String>,
) -> Result<(u16, Value)> {
    let plugin = active(&ctx.db)
        .await?
        .into_iter()
        .find(|i| i.model.slug == slug && i.spec.webhooks && i.spec.oauth_callback)
        .ok_or_else(|| Error::NotFound)?;
    let input = json!({ "method": "GET", "headers": {}, "query": query, "body": "" });
    let output = call(ctx, &plugin, "on_webhook", input).await?;
    let ok = output.ok != Some(false);
    let status = output
        .status
        .filter(|s| (200..500).contains(s))
        .unwrap_or(if ok { 200 } else { 400 });
    Ok((status, output.response.unwrap_or_else(|| json!({ "processed": ok }))))
}

/// Últimos trabalhos de um plugin, para o lojista ver o que falhou.
pub async fn recent_jobs(ctx: &AppContext, slug: &str) -> Result<Vec<Value>> {
    Ok(plugin_jobs::Entity::find()
        .filter(plugin_jobs::Column::PluginSlug.eq(slug))
        .order_by_desc(plugin_jobs::Column::CreatedAt)
        .limit(JOB_LIST)
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|j| {
            json!({
                "id": j.id,
                "event_type": j.event_type,
                "status": j.status,
                "attempts": j.attempts,
                "last_error": j.last_error,
                "created_at": j.created_at,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> IntegrationSpec {
        IntegrationSpec {
            events: vec!["order.paid".into()],
            actions: vec!["set_variant_stock".into()],
            ..Default::default()
        }
    }

    #[test]
    fn only_declared_actions_run() {
        let stock = json!({ "type": "set_variant_stock", "sku": "A", "stock_quantity": 1 });
        assert!(parse_action(&spec(), stock).is_ok());
        let other =
            json!({ "type": "set_order_external_id", "order_id": Uuid::nil(), "external_id": "1" });
        assert!(parse_action(&spec(), other).is_err());
        assert!(parse_action(&spec(), json!({ "type": "refund", "amount_cents": 1 })).is_err());
    }

    #[test]
    fn product_sync_is_an_action_of_its_own() {
        let product = json!({ "type": "upsert_product", "sku": "A", "price_cents": 100 });
        assert!(parse_action(&spec(), product.clone()).is_err());
        let declared = IntegrationSpec {
            actions: vec!["upsert_product".into()],
            ..Default::default()
        };
        assert!(parse_action(&declared, product).is_ok());
    }

    #[test]
    fn events_are_matched_by_name_or_wildcard() {
        assert!(wants(&spec(), "order.paid"));
        assert!(!wants(&spec(), "order.created"));
        let all = IntegrationSpec {
            events: vec!["*".into()],
            ..Default::default()
        };
        assert!(wants(&all, "stock.changed"));
    }
}
