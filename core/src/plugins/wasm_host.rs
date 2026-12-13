use std::{collections::{BTreeMap, HashMap}, path::PathBuf, time::Duration};

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine};
use extism::{Function, Manifest, Plugin, UserData, Wasm, PTR};
use loco_rs::{Error, Result};
use sea_orm::DatabaseConnection;
use uuid::Uuid;
use serde_json::{json, Value};

use crate::services::{
    plugin_read,
    audit::{self, AuditActor},
    plugin_data,
};
use crate::plugins::outbound::{self, Egress};
use crate::plugins::traits::{
    AddressLookup, OrderPaymentContext, PaymentIntent, PaymentProvider, ShippingItem, ShippingProvider,
    ShippingRate, StorageProvider, StoredObject, WebhookResult,
};

const WASM_EXEC_TIMEOUT_MS: u64 = 10_000;
/// An AI provider can take much longer than other plugins to answer one chat turn.
const WASM_AI_CHAT_TIMEOUT_MS: u64 = 120_000;
const WASM_MAX_MEMORY_PAGES: u32 = 1024; // 64 MB max linear memory per plugin call

/// O que o núcleo libera a um plugin: armazenamento próprio e leituras. Quem monta isto é o
/// núcleo, depois de conferir o que o manifest instalado pede em `capabilities`.
#[derive(Clone)]
pub(crate) struct HostAccess {
    pub db: DatabaseConnection,
    pub plugin_id: Uuid,
    pub slug: String,
    /// Cota do armazenamento próprio; `None` se o plugin não pediu `storage`.
    pub quota_bytes: Option<i64>,
    pub read_carts: bool,
    pub read_orders: bool,
    pub read_products: bool,
    /// Cliente da tela que o plugin está desenhando. Só com ele a função `read_customer_cart`
    /// existe, e ela só responde sobre este cliente: o plugin não escolhe outro id.
    pub scope_customer: Option<Uuid>,
}

/// No máximo, quantas chamadas de armazenamento uma execução faz.
const MAX_STORAGE_CALLS_PER_RUN: u32 = 500;

struct StorageState {
    access: HostAccess,
    runtime: tokio::runtime::Handle,
    calls: u32,
    writes: u32,
    /// Registros entregues por recurso (`carts`, `orders`, `products`), para a auditoria.
    reads: BTreeMap<&'static str, u64>,
}

#[derive(Clone, Copy)]
enum StorageOp {
    Get,
    Set,
    Delete,
    List,
    ReadCarts,
    ReadCustomerCart,
    ReadOrders,
    ReadProducts,
}

/// Entrada de uma leitura: um objeto JSON, ou vazio.
fn read_request(input: &str, function: &str) -> Result<Value> {
    if input.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str::<Value>(input)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| Error::BadRequest(format!("{function} expects a JSON object")))
}

fn page_reply(key: &str, page: plugin_read::Page) -> Value {
    let mut reply = json!({ "ok": true, "next_cursor": page.next_cursor, "has_more": page.has_more });
    reply[key] = Value::Array(page.records);
    reply
}

/// Só mensagens que o autor do plugin pode ver: erros de uso. O resto vira um texto genérico.
fn public_message(err: &Error) -> String {
    match err {
        Error::BadRequest(message) => message.clone(),
        _ => "storage is unavailable right now".to_string(),
    }
}

fn run_storage_op(state: &mut StorageState, op: StorageOp, input: &str) -> Value {
    state.calls += 1;
    if state.calls > MAX_STORAGE_CALLS_PER_RUN {
        return json!({ "ok": false, "error": "too many storage calls in one run" });
    }
    let HostAccess { db, plugin_id, quota_bytes, scope_customer, .. } = state.access.clone();
    let quota_bytes = quota_bytes.unwrap_or(0);
    let outcome: Result<Value> = state.runtime.block_on(async move {
        match op {
            StorageOp::Get => {
                let value = plugin_data::get(&db, plugin_id, input).await?;
                Ok(json!({ "ok": true, "value": value }))
            }
            StorageOp::Set => {
                let body: Value = serde_json::from_str(input)
                    .map_err(|_| Error::BadRequest("store_set expects {\"key\", \"value\"}".into()))?;
                let key = body["key"]
                    .as_str()
                    .ok_or_else(|| Error::BadRequest("store_set needs a string 'key'".into()))?;
                plugin_data::set(&db, plugin_id, key, body["value"].clone(), quota_bytes).await?;
                Ok(json!({ "ok": true }))
            }
            StorageOp::Delete => {
                let removed = plugin_data::delete(&db, plugin_id, input).await?;
                Ok(json!({ "ok": true, "removed": removed }))
            }
            StorageOp::ReadCarts => {
                let body = read_request(input, "read_carts")?;
                let carts = plugin_read::abandoned_carts(
                    &db,
                    body["idle_minutes"].as_i64(),
                    body["limit"].as_i64(),
                )
                .await?;
                Ok(json!({ "ok": true, "carts": carts }))
            }
            StorageOp::ReadCustomerCart => {
                let customer_id = scope_customer
                    .ok_or_else(|| Error::BadRequest("no customer in this context".into()))?;
                let cart = plugin_read::customer_cart(&db, customer_id).await?;
                Ok(json!({ "ok": true, "cart": cart }))
            }
            StorageOp::ReadOrders => {
                let body = read_request(input, "read_orders")?;
                let page =
                    plugin_read::orders(&db, body["cursor"].as_str(), body["limit"].as_i64()).await?;
                Ok(page_reply("orders", page))
            }
            StorageOp::ReadProducts => {
                let body = read_request(input, "read_products")?;
                let page =
                    plugin_read::products(&db, body["cursor"].as_str(), body["limit"].as_i64())
                        .await?;
                Ok(page_reply("products", page))
            }
            StorageOp::List => {
                let items = plugin_data::list(&db, plugin_id, input).await?;
                let items: Vec<Value> = items
                    .into_iter()
                    .map(|(key, value)| json!({ "key": key, "value": value }))
                    .collect();
                Ok(json!({ "ok": true, "items": items }))
            }
        }
    });
    match outcome {
        Ok(reply) => {
            if matches!(op, StorageOp::Set | StorageOp::Delete) && reply["ok"] == true {
                state.writes += 1;
            }
            let read = match op {
                StorageOp::ReadCarts => reply["carts"].as_array().map(|a| ("carts", a.len())),
                StorageOp::ReadCustomerCart => reply["cart"].is_object().then_some(("carts", 1)),
                StorageOp::ReadOrders => reply["orders"].as_array().map(|a| ("orders", a.len())),
                StorageOp::ReadProducts => {
                    reply["products"].as_array().map(|a| ("products", a.len()))
                }
                _ => None,
            };
            if let Some((resource, count)) = read.filter(|(_, count)| *count > 0) {
                *state.reads.entry(resource).or_default() += count as u64;
            }
            reply
        }
        Err(err) => {
            tracing::warn!(error = %err, "plugin storage call failed");
            json!({ "ok": false, "error": public_message(&err) })
        }
    }
}

/// As funções liberadas ao plugin (`store_*` e `read_carts`), no namespace padrão
/// `extism:host/user`. Entrada e saída são texto: chave ou prefixo puros, ou JSON para `store_set`.
fn host_functions(data: &UserData<StorageState>) -> Vec<Function> {
    let access = data
        .get()
        .ok()
        .and_then(|state| state.lock().ok().map(|s| s.access.clone()));
    let mut ops: Vec<(&str, StorageOp)> = Vec::new();
    if let Some(access) = access {
        if access.quota_bytes.is_some() {
            ops.extend([
                ("store_get", StorageOp::Get),
                ("store_set", StorageOp::Set),
                ("store_delete", StorageOp::Delete),
                ("store_list", StorageOp::List),
            ]);
        }
        if access.read_carts {
            ops.push(("read_carts", StorageOp::ReadCarts));
            if access.scope_customer.is_some() {
                ops.push(("read_customer_cart", StorageOp::ReadCustomerCart));
            }
        }
        if access.read_orders {
            ops.push(("read_orders", StorageOp::ReadOrders));
        }
        if access.read_products {
            ops.push(("read_products", StorageOp::ReadProducts));
        }
    }
    ops
    .into_iter()
    .map(|(name, op)| {
        Function::new(
            name,
            [PTR],
            [PTR],
            data.clone(),
            move |plugin, inputs, outputs, data| {
                let handle = plugin
                    .memory_handle(inputs[0].unwrap_i64() as u64)
                    .ok_or_else(|| extism::Error::msg("invalid memory pointer"))?;
                let input = plugin.memory_str(handle)?.to_string();
                let reply = {
                    let state = data.get()?;
                    let mut state = state
                        .lock()
                        .map_err(|_| extism::Error::msg("storage state poisoned"))?;
                    run_storage_op(&mut state, op, &input)
                };
                let out = plugin.memory_new(reply.to_string())?;
                outputs[0] = plugin.memory_to_val(out);
                Ok(())
            },
        )
    })
    .collect()
}

/// Executa uma função exportada em um módulo Wasm/Extism dentro de `spawn_blocking`
/// com HTTP restrito aos hosts de `egress`, que também registra o que sai.
pub(crate) async fn call_extism_json(
    wasm_path: PathBuf,
    egress: Egress,
    function_name: String,
    payload: Value,
) -> Result<Value> {
    call_extism_json_with_host(wasm_path, egress, function_name, payload, None).await
}

/// Igual a `call_extism_json`, mas libera o armazenamento próprio do plugin quando `storage` vem.
/// Sem ele, as funções `store_*` nem existem para o módulo, e um plugin que as importe não carrega.
pub(crate) async fn call_extism_json_with_host(
    wasm_path: PathBuf,
    egress: Egress,
    function_name: String,
    payload: Value,
    storage: Option<HostAccess>,
) -> Result<Value> {
    let input_str = serde_json::to_string(&payload)
        .map_err(|e| Error::string(&format!("failed to serialize plugin input: {e}")))?;
    let runtime = tokio::runtime::Handle::current();
    let storage_data = storage.as_ref().map(|access| {
        UserData::new(StorageState {
            access: access.clone(),
            runtime: runtime.clone(),
            calls: 0,
            writes: 0,
            reads: BTreeMap::new(),
        })
    });
    let mut functions = storage_data.as_ref().map(host_functions).unwrap_or_default();
    let counted = storage_data.clone();

    let timeout_ms = if function_name == "chat" {
        WASM_AI_CHAT_TIMEOUT_MS
    } else {
        WASM_EXEC_TIMEOUT_MS
    };
    let http = outbound::state(egress, Duration::from_millis(timeout_ms));
    functions.extend(outbound::host_functions(&http));
    let called = function_name.clone();
    let output = tokio::task::spawn_blocking(move || {
        let manifest = Manifest::new([Wasm::file(&wasm_path)])
            .with_timeout(Duration::from_millis(timeout_ms))
            .with_memory_max(WASM_MAX_MEMORY_PAGES);

        let mut plugin = Plugin::new(&manifest, functions, true)
            .map_err(|e| Error::string(&format!("failed to load wasm plugin: {e}")))?;

        let raw_output = plugin
            .call::<&str, String>(&function_name, &input_str)
            .map_err(|e| {
                // Exibe a causa raiz amigável no toast do Admin (ex.: Connection refused, 403, 404)
                let root = e.root_cause().to_string();
                Error::BadRequest(format!("wasm plugin '{function_name}' failed: {root}"))
            })?;

        serde_json::from_str::<Value>(&raw_output).map_err(|e| {
            Error::string(&format!(
                "wasm plugin '{function_name}' returned invalid JSON: {e}"
            ))
        })
    })
    .await
    .map_err(|e| Error::string(&format!("wasm plugin task panicked: {e}")))?;

    outbound::flush(&http, &called).await;

    // Uma linha de auditoria por execução, não uma por gravação: um plugin que grava mil chaves
    // não enche o log, e ainda dá para ver quem mexeu e quantas vezes.
    if let (Some(access), Some(data)) = (storage, counted) {
        let (writes, reads) = data
            .get()
            .ok()
            .and_then(|s| s.lock().ok().map(|s| (s.writes, s.reads.clone())))
            .unwrap_or_default();
        // Mesma regra para leituras: uma linha por execução, com quantos registros de cada tipo.
        if !reads.is_empty() {
            let _ = audit::record(
                &access.db,
                &AuditActor::plugin(&access.slug),
                "plugin_data.read",
                "plugin",
                access.plugin_id.to_string(),
                json!(reads),
            )
            .await;
        }
        if writes > 0 {
            let _ = audit::record(
                &access.db,
                &AuditActor::plugin(&access.slug),
                "plugin_data.write",
                "plugin",
                access.plugin_id.to_string(),
                json!({ "writes": writes }),
            )
            .await;
        }
    }
    output
}

pub struct ExtismPaymentProvider {
    pub slug: String,
    pub wasm_path: PathBuf,
    pub egress: Egress,
}

#[async_trait]
impl PaymentProvider for ExtismPaymentProvider {
    fn slug(&self) -> &'static str {
        // Retorna um identificador genérico; o slug real do plugin é persistido pelo chamador
        "extism-wasm"
    }

    async fn create_payment(
        &self,
        order_ctx: OrderPaymentContext,
        config: Value,
    ) -> Result<PaymentIntent> {
        let input = json!({
            "order": order_ctx,
            "config": config,
        });

        let out = call_extism_json(
            self.wasm_path.clone(),
            self.egress.clone(),
            "create_payment".to_string(),
            input,
        )
        .await?;

        serde_json::from_value::<PaymentIntent>(out)
            .map_err(|e| Error::string(&format!("invalid PaymentIntent from wasm plugin: {e}")))
    }

    async fn handle_webhook(
        &self,
        headers: HashMap<String, String>,
        body: Vec<u8>,
        config: Value,
    ) -> Result<WebhookResult> {
        let body_text = String::from_utf8_lossy(&body).to_string();
        let input = json!({
            "headers": headers,
            "body": body_text,
            "config": config,
        });

        let out = call_extism_json(
            self.wasm_path.clone(),
            self.egress.clone(),
            "handle_webhook".to_string(),
            input,
        )
        .await?;

        serde_json::from_value::<WebhookResult>(out)
            .map_err(|e| Error::string(&format!("invalid WebhookResult from wasm plugin: {e}")))
    }
}

pub struct ExtismShippingProvider {
    pub slug: String,
    pub wasm_path: PathBuf,
    pub egress: Egress,
}

#[async_trait]
impl ShippingProvider for ExtismShippingProvider {
    fn slug(&self) -> &'static str {
        "extism-wasm"
    }

    async fn calculate_rates(
        &self,
        origin_zip: String,
        dest_zip: String,
        items: Vec<ShippingItem>,
        config: Value,
    ) -> Result<Vec<ShippingRate>> {
        let input = json!({
            "origin_zip": origin_zip,
            "dest_zip": dest_zip,
            "items": items,
            "config": config,
        });

        let out = call_extism_json(
            self.wasm_path.clone(),
            self.egress.clone(),
            "calculate_rates".to_string(),
            input,
        )
        .await?;

        serde_json::from_value::<Vec<ShippingRate>>(out)
            .map_err(|e| Error::string(&format!("invalid ShippingRate[] from wasm plugin: {e}")))
    }
}

/// Funções do núcleo que só existem para a conferência do pacote: ela carrega o módulo para ver
/// o que ele exporta e nunca chama nada. Só as que o manifest declara são registradas, para que
/// um módulo que importa uma função não declarada continue sendo recusado.
fn inspection_host_functions(names: &[&'static str]) -> Vec<Function> {
    names
        .iter()
        .copied()
        .map(|name| {
            Function::new(name, [PTR], [PTR], UserData::new(()), |_, _, _, _| {
                Err(extism::Error::msg("host functions are not available during inspection"))
            })
        })
        .collect()
}

/// Carrega o módulo no sandbox, sem rede e sem chamar funções, e devolve os exports ausentes.
/// `host_functions` são as funções do núcleo que o manifest aprovado libera ao módulo.
pub async fn missing_exports(
    wasm: Vec<u8>,
    required: Vec<&'static str>,
    host_functions: Vec<&'static str>,
) -> Result<Vec<String>> {
    tokio::task::spawn_blocking(move || {
        let manifest = Manifest::new([Wasm::data(wasm)])
            .with_timeout(Duration::from_millis(WASM_EXEC_TIMEOUT_MS))
            .with_memory_max(WASM_MAX_MEMORY_PAGES);
        let functions = inspection_host_functions(&host_functions);
        let plugin = Plugin::new(&manifest, functions, true)
            .map_err(|e| Error::BadRequest(format!("failed to load wasm plugin: {e}")))?;
        Ok(required
            .iter()
            .filter(|name| !plugin.function_exists(name))
            .map(|name| (*name).to_string())
            .collect())
    })
    .await
    .map_err(|e| Error::string(&format!("wasm inspection task panicked: {e}")))?
}

/// Chamada de teste da versão nova, antes de ela substituir a que está ligada. Só roda se o
/// módulo exportar `self_test`. As funções do núcleo existem, mas respondem com erro: o teste não
/// lê dados da loja nem do plugin. A rede segue `egress`.
pub(crate) async fn self_test(
    wasm: Vec<u8>,
    host_functions: Vec<&'static str>,
    egress: Egress,
    input: Value,
) -> Result<()> {
    let input = input.to_string();
    let timeout = Duration::from_millis(WASM_EXEC_TIMEOUT_MS);
    let http = outbound::state(egress, timeout);
    let mut functions = inspection_host_functions(&host_functions);
    functions.extend(outbound::host_functions(&http));
    let outcome = tokio::task::spawn_blocking(move || {
        let manifest = Manifest::new([Wasm::data(wasm)])
            .with_timeout(timeout)
            .with_memory_max(WASM_MAX_MEMORY_PAGES);
        let mut plugin = Plugin::new(&manifest, functions, true)
            .map_err(|e| Error::BadRequest(format!("failed to load wasm plugin: {e}")))?;
        if !plugin.function_exists("self_test") {
            return Ok(());
        }
        let raw = plugin
            .call::<&str, String>("self_test", &input)
            .map_err(|e| Error::BadRequest(format!("self_test failed: {}", e.root_cause())))?;
        let reply: Value = serde_json::from_str(&raw)
            .map_err(|_| Error::BadRequest("self_test returned invalid JSON".into()))?;
        if reply["ok"] == true {
            return Ok(());
        }
        let reason = reply["error"].as_str().unwrap_or("self_test did not answer ok: true");
        Err(Error::BadRequest(reason.chars().take(300).collect()))
    })
    .await
    .map_err(|e| Error::string(&format!("wasm plugin task panicked: {e}")))?;
    outbound::flush(&http, "self_test").await;
    outcome
}

/// Consulta um plugin do tipo `address`. `None` significa código postal não encontrado.
pub async fn lookup_address(
    wasm_path: PathBuf,
    egress: Egress,
    zip: String,
    config: Value,
) -> Result<Option<AddressLookup>> {
    let input = json!({ "zip": zip, "config": config });
    let out = call_extism_json(wasm_path, egress, "lookup_address".to_string(), input).await?;

    serde_json::from_value::<Option<AddressLookup>>(out)
        .map_err(|e| Error::string(&format!("invalid AddressLookup from wasm plugin: {e}")))
}

pub struct ExtismStorageProvider {
    pub slug: String,
    pub wasm_path: PathBuf,
    pub egress: Egress,
}

#[async_trait]
impl StorageProvider for ExtismStorageProvider {
    fn slug(&self) -> &'static str {
        "extism-wasm"
    }

    async fn upload(
        &self,
        key: String,
        content_type: String,
        bytes: Vec<u8>,
        config: Value,
    ) -> Result<StoredObject> {
        let now = chrono::Utc::now();
        let input = json!({
            "key": key,
            "content_type": content_type,
            "data_base64": STANDARD.encode(&bytes),
            "amz_date": now.format("%Y%m%dT%H%M%SZ").to_string(),
            "date_stamp": now.format("%Y%m%d").to_string(),
            "config": config,
        });

        let out = call_extism_json(
            self.wasm_path.clone(),
            self.egress.clone(),
            "upload_object".to_string(),
            input,
        )
        .await?;

        serde_json::from_value::<StoredObject>(out)
            .map_err(|e| Error::string(&format!("invalid StoredObject from wasm plugin: {e}")))
    }

    async fn delete(&self, key: String, config: Value) -> Result<()> {
        let now = chrono::Utc::now();
        let input = json!({
            "key": key,
            "amz_date": now.format("%Y%m%dT%H%M%SZ").to_string(),
            "date_stamp": now.format("%Y%m%d").to_string(),
            "config": config,
        });

        let _ = call_extism_json(
            self.wasm_path.clone(),
            self.egress.clone(),
            "delete_object".to_string(),
            input,
        )
        .await?;

        Ok(())
    }
}

#[cfg(test)]
mod inspection_tests {
    use super::*;

    /// Needs a compiled plugin that imports `store_*`. Run with
    /// `OXID_STORAGE_WASM=/path/to/plugin.wasm cargo test inspection -- --ignored`.
    #[tokio::test]
    #[ignore = "needs OXID_STORAGE_WASM"]
    async fn module_importing_storage_loads_only_when_declared() {
        let path = std::env::var("OXID_STORAGE_WASM").expect("OXID_STORAGE_WASM");
        let wasm = std::fs::read(path).unwrap();

        let missing = missing_exports(wasm.clone(), vec!["on_webhook"], vec!["store_get", "store_set", "store_delete", "store_list"])
            .await
            .unwrap();
        assert!(missing.is_empty(), "{missing:?}");

        let err = missing_exports(wasm, vec!["on_webhook"], vec![])
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("store_"), "{err}");
    }
}
