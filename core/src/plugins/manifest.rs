use std::io::{Cursor, Read};

use loco_rs::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::ZipArchive;

use crate::services::{events, plugin_data, plugin_read, versioning};

const ALLOWED_TYPES: [&str; 8] = [
    "payment",
    "shipping",
    "storage",
    "address",
    "email",
    "ai",
    "integration",
    "event_hook",
];
pub const CATEGORIES: [&str; 8] = [
    "payments",
    "shipping",
    "address",
    "storage",
    "marketing",
    "fiscal",
    "ai",
    "other",
];

/// Categoria usada quando o manifest não informa uma.
pub fn default_category(plugin_type: &str) -> &'static str {
    match plugin_type {
        "payment" => "payments",
        "shipping" => "shipping",
        "address" => "address",
        "storage" => "storage",
        "email" => "marketing",
        "ai" => "ai",
        _ => "other",
    }
}

const MAX_AGENTS_MD_BYTES: u64 = 64 * 1024;
const WASM_MAGIC: [u8; 4] = [0x00, 0x61, 0x73, 0x6d]; // \0asm

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CardForm {
    #[serde(default)]
    pub when: Option<CardFormWhen>,
}

/// A card form whose fields belong to the gateway's own script: the browser hands the card to the
/// gateway and the store only gets a one-time token. The storefront loads nothing but the scripts
/// of the providers it knows (`CARD_TOKEN_PROVIDERS`), never one named by a plugin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CardTokenForm {
    pub provider: String,
    /// `key` of the `config_schema` field holding the gateway's public key. Not a secret: the
    /// storefront receives it.
    pub public_key_setting: String,
}

pub const CARD_TOKEN_PROVIDERS: [&str; 1] = ["mercadopago"];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CardFormWhen {
    /// `key` of a field of `config_schema`.
    pub setting: String,
    pub equals: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfigField {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub field_type: String, // text | password | boolean | number | select
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Ações que um plugin `integration` pode pedir ao core.
pub const INTEGRATION_ACTIONS: [&str; 6] = [
    "upsert_shipment",
    "update_return",
    "set_order_external_id",
    "set_variant_stock",
    "upsert_product",
    "record_invoice",
];

/// O que um plugin `integration` usa. Vale como parte das permissões revisadas na instalação.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IntegrationSpec {
    /// Eventos de domínio recebidos em `on_event`, ou `*`.
    #[serde(default)]
    pub events: Vec<String>,
    /// Aceita webhooks de entrada em `on_webhook`.
    #[serde(default)]
    pub webhooks: bool,
    /// Intervalo de `on_schedule`, em minutos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_minutes: Option<u32>,
    #[serde(default)]
    pub actions: Vec<String>,
    /// Recebe o pedido completo, com e-mail e endereço do cliente.
    #[serde(default)]
    pub order_details: bool,
    /// Receives what an invoice needs: the customer's name and CPF or CNPJ, the address and the
    /// items. A grant of its own, so `order_details` never starts carrying the document.
    #[serde(default, skip_serializing_if = "is_false")]
    pub invoice_data: bool,
    /// The webhook address also answers `GET`, for the return of an OAuth authorization.
    #[serde(default, skip_serializing_if = "is_false")]
    pub oauth_callback: bool,
}

impl IntegrationSpec {
    /// `has_panels`: um plugin que só desenha painéis no Admin não precisa de evento nem webhook.
    fn validate(&self, has_panels: bool) -> Result<()> {
        let bad = |message: String| Err(Error::BadRequest(message));
        if !has_panels && self.events.is_empty() && !self.webhooks && self.schedule_minutes.is_none() {
            return bad("integration needs events, webhooks, schedule_minutes or admin_panels".into());
        }
        if self.oauth_callback && !self.webhooks {
            return bad("oauth_callback needs webhooks".into());
        }
        if let Some(unknown) = self
            .events
            .iter()
            .find(|e| !events::is_valid_subscription_event(e))
        {
            return bad(format!("unknown event '{unknown}'"));
        }
        if let Some(unknown) = self
            .actions
            .iter()
            .find(|a| !INTEGRATION_ACTIONS.contains(&a.as_str()))
        {
            return bad(format!("unknown action '{unknown}'"));
        }
        if self
            .schedule_minutes
            .is_some_and(|m| !(5..=10_080).contains(&m))
        {
            return bad("schedule_minutes must be between 5 and 10080".into());
        }
        Ok(())
    }
}

fn default_data_version() -> u32 {
    1
}

fn is_first_data_version(v: &u32) -> bool {
    *v == 1
}

/// Maior `data_version` aceito.
pub const MAX_DATA_VERSION: u32 = 1000;

/// Quanto armazenamento próprio o plugin pede. O lojista aprova ao instalar.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StorageSpec {
    #[serde(default = "default_storage_kb")]
    pub max_kb: u32,
}

fn default_storage_kb() -> u32 {
    plugin_data::DEFAULT_QUOTA_KB
}

/// O que o plugin pede ao núcleo além de rede e eventos. Cada item é revisado na instalação.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CapabilitySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<StorageSpec>,
    /// Dados da loja que o plugin lê por funções do núcleo (`carts`, `orders`, `products`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<String>,
    /// Painéis que o plugin desenha nas telas do Admin, em lugares fixos.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub admin_panels: Vec<AdminPanelSpec>,
}

/// Onde um plugin pode pôr um painel. Cada lugar é revisado pelo lojista.
pub const ADMIN_PANEL_SLOTS: [&str; 1] = ["customer.detail"];
const MAX_ADMIN_PANELS: usize = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminPanelSpec {
    pub slot: String,
    pub title: String,
}

impl CapabilitySpec {
    fn validate(&self) -> Result<()> {
        if let Some(storage) = &self.storage {
            if !(1..=plugin_data::MAX_QUOTA_KB).contains(&storage.max_kb) {
                return Err(Error::BadRequest(format!(
                    "capabilities.storage.max_kb must be between 1 and {}",
                    plugin_data::MAX_QUOTA_KB
                )));
            }
        }
        if self.admin_panels.len() > MAX_ADMIN_PANELS {
            return Err(Error::BadRequest(format!(
                "capabilities.admin_panels allows at most {MAX_ADMIN_PANELS} panels"
            )));
        }
        for panel in &self.admin_panels {
            if !ADMIN_PANEL_SLOTS.contains(&panel.slot.as_str()) {
                return Err(Error::BadRequest(format!(
                    "capabilities.admin_panels: unknown slot '{}'. Allowed: {}",
                    panel.slot,
                    ADMIN_PANEL_SLOTS.join(", ")
                )));
            }
            let chars = panel.title.trim().chars().count();
            if !(1..=60).contains(&chars) {
                return Err(Error::BadRequest(
                    "capabilities.admin_panels: title must have 1 to 60 characters".into(),
                ));
            }
        }
        for resource in &self.read {
            if !plugin_read::READ_RESOURCES.contains(&resource.as_str()) {
                return Err(Error::BadRequest(format!(
                    "capabilities.read: unknown resource '{resource}'. Allowed: {}",
                    plugin_read::READ_RESOURCES.join(", ")
                )));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub plugin_type: String,
    /// Organização no Admin. As funções exigidas continuam vindo de `type`.
    #[serde(default)]
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_oxidstore_version: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub config_schema: Vec<ConfigField>,
    /// Only `payment`: the ways to pay the plugin offers (`pix`, `boleto`, `credit_card`). The checkout
    /// asks the customer to pick one and sends it as `payment_method`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub payment_methods: Vec<String>,
    /// Only `payment`: the gateway needs the payer's name and CPF or CNPJ.
    #[serde(default, skip_serializing_if = "is_false")]
    pub requires_document: bool,
    /// Only `payment`: the plugin can take the card typed in the checkout. With `when`, only while
    /// that setting of the plugin has that value, so the owner can choose between the form in the
    /// store and the gateway's own page. Needs `credit_card` in `payment_methods`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_form: Option<CardForm>,
    /// Only `payment`: card fields served by the gateway's script; the plugin gets a token, never
    /// the card. Needs `credit_card` in `payment_methods`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_token_form: Option<CardTokenForm>,
    /// Only `payment`: the gateway wants the delivery address (for a boleto, for example).
    #[serde(default, skip_serializing_if = "is_false")]
    pub requires_address: bool,
    /// Only `payment`: the plugin splits a card charge into the `installments` the core sends in the
    /// order. Without it the core never offers installments through this plugin. Needs
    /// `credit_card` in `payment_methods`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub supports_installments: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration: Option<IntegrationSpec>,
    /// Capacidades extras (armazenamento próprio). Só plugins `integration` podem usar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<CapabilitySpec>,
    /// Formato dos dados guardados pelo plugin. Sobe quando uma versão muda esse formato; acima
    /// de 1 o plugin precisa exportar `migrate`. Fica fora do JSON enquanto for 1, para que o
    /// conteúdo (e o hash) dos pacotes antigos não mude.
    #[serde(default = "default_data_version", skip_serializing_if = "is_first_data_version")]
    pub data_version: u32,
    /// Conteúdo do `AGENTS.md` opcional do pacote: instruções para quem integra o plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_md: Option<String>,
}

pub struct ExtractedPluginPackage {
    pub manifest: PluginManifest,
    pub manifest_raw: Vec<u8>,
    pub wasm_bytes: Vec<u8>,
}

/// Valor devolvido pelo Admin no lugar de um segredo salvo. Recebê-lo de volta mantém o segredo.
pub const SECRET_MASK: &str = "••••••••";

impl PluginManifest {
    /// Whether this plugin can split a card charge: it declared `supports_installments` and takes
    /// cards. The core offers installments only through such a plugin.
    pub fn offers_installments(&self) -> bool {
        self.plugin_type == "payment"
            && self.supports_installments
            && self.payment_methods.iter().any(|m| m == "credit_card")
    }

    /// Whether the checkout must show the card form, given the plugin's saved settings. A setting
    /// that was never saved counts as its default.
    pub fn card_token_public_key(&self, config: &Value) -> Option<(String, String)> {
        let form = self.card_token_form.as_ref()?;
        let key = config.get(&form.public_key_setting)?.as_str()?.trim();
        (!key.is_empty()).then(|| (form.provider.clone(), key.to_string()))
    }

    pub fn card_form_enabled(&self, config: &Value) -> bool {
        let Some(form) = &self.card_form else {
            return false;
        };
        let Some(when) = &form.when else {
            return true;
        };
        let saved = config.get(&when.setting).and_then(Value::as_str).map(String::from);
        let current = saved.or_else(|| {
            self.config_schema
                .iter()
                .find(|f| f.key == when.setting)
                .and_then(|f| f.default.as_ref())
                .and_then(Value::as_str)
                .map(String::from)
        });
        current.as_deref() == Some(when.equals.as_str())
    }
}

impl ConfigField {
    pub fn is_secret(&self) -> bool {
        self.secret || matches!(self.field_type.as_str(), "password" | "secret")
    }
}

impl PluginManifest {
    /// Funções que o `plugin.wasm` precisa exportar.
    pub fn required_exports(&self) -> Vec<&'static str> {
        let Some(spec) = self.integration.as_ref().filter(|_| self.plugin_type == "integration")
        else {
            return required_exports(&self.plugin_type).to_vec();
        };
        [
            (!self.admin_panels().is_empty(), "admin_panel"),
            (self.data_version > 1, "migrate"),
            (!spec.events.is_empty(), "on_event"),
            (spec.webhooks, "on_webhook"),
            (spec.schedule_minutes.is_some(), "on_schedule"),
        ]
        .into_iter()
        .filter_map(|(used, name)| used.then_some(name))
        .collect()
    }

    /// Tudo o que o lojista concede ao ativar: domínios, ações e dados.
    pub fn grants(&self) -> Vec<String> {
        let mut grants = self.permissions.clone();
        if let Some(spec) = &self.integration {
            grants.extend(spec.events.iter().map(|e| format!("event:{e}")));
            grants.extend(spec.actions.iter().map(|a| format!("action:{a}")));
            if spec.order_details {
                grants.push("data:order_details".to_string());
            }
            if spec.invoice_data {
                grants.push("data:invoice".to_string());
            }
            if spec.oauth_callback {
                grants.push("inbound:oauth_callback".to_string());
            }
            if spec.webhooks {
                grants.push("inbound:webhooks".to_string());
            }
        }
        if self.storage_quota_bytes().is_some() {
            grants.push("capability:storage".to_string());
        }
        for panel in self.admin_panels() {
            grants.push(format!("admin_panel:{}", panel.slot));
        }
        for resource in self.read_resources() {
            grants.push(format!("capability:read:{resource}"));
        }
        grants
    }

    /// Whether customer or store data reaches the plugin in a way that limits it to the exact
    /// hosts the owner approved.
    pub fn reads_store_data(&self) -> bool {
        !self.read_resources().is_empty()
            || (self.plugin_type == "integration"
                && self.integration.as_ref().is_some_and(|i| i.invoice_data))
    }

    /// Recursos que o plugin lê do núcleo; vazio se não pediu ou se não é `integration`.
    pub fn read_resources(&self) -> Vec<&str> {
        if self.plugin_type != "integration" {
            return Vec::new();
        }
        let mut list: Vec<&str> = self
            .capabilities
            .as_ref()
            .map(|c| c.read.iter().map(String::as_str).collect())
            .unwrap_or_default();
        list.sort_unstable();
        list.dedup();
        list
    }

    /// Painéis de Admin que o plugin declarou; vazio se não é `integration`.
    pub fn admin_panels(&self) -> Vec<&AdminPanelSpec> {
        if self.plugin_type != "integration" {
            return Vec::new();
        }
        self.capabilities
            .as_ref()
            .map(|c| c.admin_panels.iter().collect())
            .unwrap_or_default()
    }

    /// Funções do núcleo que o módulo pode importar, segundo o que o lojista aprovou.
    pub fn host_function_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.storage_quota_bytes().is_some() {
            names.extend(["store_get", "store_set", "store_delete", "store_list"]);
        }
        if self.read_resources().contains(&"carts") {
            names.extend(["read_carts", "read_customer_cart"]);
        }
        if self.read_resources().contains(&"orders") {
            names.push("read_orders");
        }
        if self.read_resources().contains(&"products") {
            names.push("read_products");
        }
        names
    }

    /// Cota de armazenamento própria, em bytes; `None` se o plugin não pediu.
    pub fn storage_quota_bytes(&self) -> Option<i64> {
        if self.plugin_type != "integration" {
            return None;
        }
        self.capabilities
            .as_ref()
            .and_then(|c| c.storage.as_ref())
            .map(|s| i64::from(s.max_kb) * 1024)
    }

    /// Troca os segredos preenchidos pela máscara.
    pub fn mask_secrets(&self, mut config: Value) -> Value {
        if let Some(map) = config.as_object_mut() {
            for field in self.config_schema.iter().filter(|f| f.is_secret()) {
                if let Some(value) = map.get_mut(&field.key) {
                    if !is_blank(value) {
                        *value = Value::String(SECRET_MASK.to_string());
                    }
                }
            }
        }
        config
    }

    /// Recoloca o segredo salvo onde o formulário devolveu a máscara.
    pub fn restore_secrets(&self, mut incoming: Value, saved: &Value) -> Value {
        if let Some(map) = incoming.as_object_mut() {
            for field in self.config_schema.iter().filter(|f| f.is_secret()) {
                if map.get(&field.key).and_then(Value::as_str) == Some(SECRET_MASK) {
                    match saved.get(&field.key) {
                        Some(old) => map.insert(field.key.clone(), old.clone()),
                        None => map.remove(&field.key),
                    };
                }
            }
        }
        incoming
    }

    /// Configuração que acompanha a troca de `self` para `next`.
    /// `snapshot` é a configuração guardada de `next`; os valores atuais prevalecem.
    pub fn carry_config(&self, current: &Value, next: &PluginManifest, snapshot: Option<&Value>) -> Value {
        let mut out = snapshot
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(map) = current.as_object() {
            for (key, value) in map {
                out.insert(key.clone(), value.clone());
            }
        }
        // Um segredo não pode virar campo legível em outra versão.
        for field in self.config_schema.iter().filter(|f| f.is_secret()) {
            if !next.config_schema.iter().any(|f| f.key == field.key && f.is_secret()) {
                out.remove(&field.key);
            }
        }
        Value::Object(out)
    }

    /// Chaves obrigatórias sem valor.
    pub fn missing_required(&self, config: &Value) -> Vec<String> {
        self.config_schema
            .iter()
            .filter(|f| f.required && config.get(&f.key).map_or(true, is_blank))
            .map(|f| f.key.clone())
            .collect()
    }
}

pub const PAYMENT_METHODS: [&str; 3] = ["pix", "boleto", "credit_card"];

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty())
}

/// Funções que o `plugin.wasm` precisa exportar para cada tipo.
pub fn required_exports(plugin_type: &str) -> &'static [&'static str] {
    match plugin_type {
        "payment" => &["create_payment", "handle_webhook"],
        "shipping" => &["calculate_rates"],
        "storage" => &["upload_object", "delete_object"],
        "address" => &["lookup_address"],
        "email" => &["send_email"],
        "ai" => &["chat"],
        _ => &[],
    }
}

/// Quem lê dados da loja diz cada host: o lojista não tem como aprovar um curinga.
fn check_read_hosts(manifest: &PluginManifest) -> Result<()> {
    let wildcard = manifest
        .permissions
        .iter()
        .find(|h| h.contains(['*', '?', '[']));
    match wildcard {
        Some(host) if manifest.reads_store_data() => Err(Error::BadRequest(format!(
            "a plugin that reads store data must name each host, '{host}' is a pattern"
        ))),
        _ => Ok(()),
    }
}

fn check_card_token_form(manifest: &PluginManifest) -> Result<()> {
    let Some(form) = &manifest.card_token_form else {
        return Ok(());
    };
    let bad = |m: &str| Err(Error::BadRequest(m.to_string()));
    if manifest.plugin_type != "payment" || !manifest.payment_methods.iter().any(|m| m == "credit_card") {
        return bad("card_token_form is only for payment plugins that offer credit_card");
    }
    if manifest.card_form.is_some() {
        return bad("a plugin declares card_form or card_token_form, not both");
    }
    if !CARD_TOKEN_PROVIDERS.contains(&form.provider.as_str()) {
        return bad("unknown card_token_form.provider");
    }
    match manifest.config_schema.iter().find(|f| f.key == form.public_key_setting) {
        Some(field) if !field.is_secret() => Ok(()),
        _ => bad("card_token_form.public_key_setting must be a non-secret field of config_schema"),
    }
}

/// `supports_installments` only makes sense for a payment plugin that takes cards.
fn check_supports_installments(manifest: &PluginManifest) -> Result<()> {
    if manifest.supports_installments
        && (manifest.plugin_type != "payment"
            || !manifest.payment_methods.iter().any(|m| m == "credit_card"))
    {
        return Err(Error::BadRequest(
            "supports_installments is only for payment plugins that offer credit_card".to_string(),
        ));
    }
    Ok(())
}

fn validate_slug(slug: &str) -> Result<()> {
    let valid = !slug.is_empty()
        && slug.len() <= 64
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');

    if !valid || slug == "pix-mock" || slug == "local-storage" {
        return Err(Error::BadRequest(format!(
            "invalid or reserved plugin slug '{slug}' (use lowercase a-z, 0-9 and '-')"
        )));
    }
    Ok(())
}

/// Valida e extrai `manifest.json` e `plugin.wasm` de um pacote `.zip` / `.oxid`.
pub fn parse_plugin_zip(bytes: Vec<u8>) -> Result<ExtractedPluginPackage> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| Error::BadRequest(format!("invalid .zip/.oxid archive: {e}")))?;

    let mut manifest_raw: Option<Vec<u8>> = None;
    let mut wasm_bytes: Option<Vec<u8>> = None;

    let mut agents_md: Option<String> = None;

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| Error::BadRequest(format!("failed to read archive entry: {e}")))?;

        let name = file.name().trim_start_matches("./").to_string();
        if name.contains("..") {
            return Err(Error::BadRequest(
                "archive contains unsafe path traversal".to_string(),
            ));
        }

        if name == "manifest.json" || name.ends_with("/manifest.json") {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .map_err(|e| Error::BadRequest(format!("failed to read manifest.json: {e}")))?;
            manifest_raw = Some(buf);
        } else if name == "plugin.wasm" || name.ends_with("/plugin.wasm") {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .map_err(|e| Error::BadRequest(format!("failed to read plugin.wasm: {e}")))?;
            wasm_bytes = Some(buf);
        } else if name == "AGENTS.md" || name.ends_with("/AGENTS.md") {
            let mut text = String::new();
            file.take(MAX_AGENTS_MD_BYTES + 1)
                .read_to_string(&mut text)
                .map_err(|e| Error::BadRequest(format!("failed to read AGENTS.md: {e}")))?;
            if text.len() as u64 > MAX_AGENTS_MD_BYTES {
                return Err(Error::BadRequest("AGENTS.md exceeds 64 KB".to_string()));
            }
            agents_md = Some(text);
        }
    }

    let manifest_raw = manifest_raw
        .ok_or_else(|| Error::BadRequest("package is missing manifest.json".to_string()))?;
    let wasm_bytes = wasm_bytes
        .ok_or_else(|| Error::BadRequest("package is missing plugin.wasm".to_string()))?;

    if wasm_bytes.len() < 8 || wasm_bytes[..4] != WASM_MAGIC {
        return Err(Error::BadRequest(
            "plugin.wasm is not a valid WebAssembly module".to_string(),
        ));
    }

    let mut manifest: PluginManifest = serde_json::from_slice(&manifest_raw)
        .map_err(|e| Error::BadRequest(format!("invalid manifest.json: {e}")))?;

    // Só o arquivo do pacote vale; um `agents_md` escrito no manifest.json é descartado.
    manifest.agents_md = agents_md;

    validate_slug(&manifest.slug)?;

    if !ALLOWED_TYPES.contains(&manifest.plugin_type.as_str()) {
        return Err(Error::BadRequest(format!(
            "invalid plugin type '{}'. Allowed: {}",
            manifest.plugin_type,
            ALLOWED_TYPES.join(", ")
        )));
    }

    if manifest.plugin_type != "payment"
        && (!manifest.payment_methods.is_empty() || manifest.requires_document)
    {
        return Err(Error::BadRequest(
            "payment_methods and requires_document are only for payment plugins".to_string(),
        ));
    }
    check_supports_installments(&manifest)?;
    check_card_token_form(&manifest)?;
    if let Some(form) = &manifest.card_form {
        if manifest.plugin_type != "payment" || !manifest.payment_methods.iter().any(|m| m == "credit_card") {
            return Err(Error::BadRequest(
                "card_form is only for payment plugins that offer credit_card".to_string(),
            ));
        }
        if let Some(when) = &form.when {
            if !manifest.config_schema.iter().any(|f| f.key == when.setting) {
                return Err(Error::BadRequest(format!(
                    "card_form.when.setting '{}' is not a field of config_schema",
                    when.setting
                )));
            }
        }
    }
    if let Some(unknown) = manifest
        .payment_methods
        .iter()
        .find(|m| !PAYMENT_METHODS.contains(&m.as_str()))
    {
        return Err(Error::BadRequest(format!(
            "unknown payment method '{unknown}'. Allowed: {}",
            PAYMENT_METHODS.join(", ")
        )));
    }

    if manifest.plugin_type == "integration" {
        let has_panels = manifest
            .capabilities
            .as_ref()
            .is_some_and(|c| !c.admin_panels.is_empty());
        manifest
            .integration
            .as_ref()
            .ok_or_else(|| {
                Error::BadRequest("integration plugins need the 'integration' section".to_string())
            })?
            .validate(has_panels)?;
        if let Some(capabilities) = &manifest.capabilities {
            capabilities.validate()?;
        }
        check_read_hosts(&manifest)?;
        if !(1..=MAX_DATA_VERSION).contains(&manifest.data_version) {
            return Err(Error::BadRequest(format!(
                "data_version must be between 1 and {MAX_DATA_VERSION}"
            )));
        }
        if manifest.data_version > 1 && manifest.storage_quota_bytes().is_none() {
            return Err(Error::BadRequest(
                "data_version above 1 needs capabilities.storage".into(),
            ));
        }
    } else {
        manifest.integration = None;
        manifest.capabilities = None;
    }

    versioning::parse("version", &manifest.version)?;
    if let Some(min) = &manifest.min_oxidstore_version {
        versioning::parse("min_oxidstore_version", min)?;
    }
    if manifest.category.is_empty() {
        manifest.category = default_category(&manifest.plugin_type).to_string();
    }
    if !CATEGORIES.contains(&manifest.category.as_str()) {
        return Err(Error::BadRequest(format!(
            "invalid category '{}'. Allowed: {}",
            manifest.category,
            CATEGORIES.join(", ")
        )));
    }

    Ok(ExtractedPluginPackage {
        manifest,
        manifest_raw,
        wasm_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> PluginManifest {
        serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "payment",
            "config_schema": [
                { "key": "token", "label": "Token", "type": "password", "required": true },
                { "key": "sandbox", "label": "Sandbox", "type": "boolean", "required": true }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn the_card_form_follows_the_setting_the_owner_chose() {
        let manifest: PluginManifest = serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "payment",
            "payment_methods": ["pix", "credit_card"],
            "config_schema": [
                { "key": "card_checkout", "label": "Card", "type": "select", "default": "hosted",
                  "options": ["hosted", "own_form"] }
            ],
            "card_form": { "when": { "setting": "card_checkout", "equals": "own_form" } }
        }))
        .unwrap();
        // Never saved: the default (the gateway's page) applies.
        assert!(!manifest.card_form_enabled(&json!({})));
        assert!(!manifest.card_form_enabled(&json!({ "card_checkout": "hosted" })));
        assert!(manifest.card_form_enabled(&json!({ "card_checkout": "own_form" })));
        // A plugin without `card_form` never shows one.
        assert!(!self::tests::manifest().card_form_enabled(&json!({})));
    }

    fn with_installments(plugin_type: &str, methods: serde_json::Value) -> PluginManifest {
        serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": plugin_type,
            "payment_methods": methods, "supports_installments": true
        }))
        .unwrap()
    }

    #[test]
    fn supports_installments_needs_a_payment_plugin_with_cards() {
        assert!(check_supports_installments(&with_installments("payment", json!(["pix", "credit_card"]))).is_ok());
        assert!(check_supports_installments(&with_installments("payment", json!(["pix"]))).is_err());
        assert!(check_supports_installments(&with_installments("payment", json!([]))).is_err());
        assert!(check_supports_installments(&with_installments("shipping", json!([]))).is_err());
        // Without the flag nothing is checked, and it stays out of the saved manifest.
        let plain = manifest();
        assert!(!plain.supports_installments);
        assert!(check_supports_installments(&plain).is_ok());
        assert!(serde_json::to_value(&plain).unwrap().get("supports_installments").is_none());
    }

    #[test]
    fn unknown_manifest_fields_are_ignored() {
        let m: PluginManifest = serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "payment", "field_from_the_future": 1
        }))
        .unwrap();
        assert!(!m.supports_installments);
    }

    fn integration_with(capabilities: serde_json::Value) -> PluginManifest {
        serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "integration",
            "integration": { "events": ["order.paid"] },
            "capabilities": capabilities
        }))
        .unwrap()
    }

    #[test]
    fn storage_is_a_reviewed_grant_with_its_own_quota() {
        let with = integration_with(json!({ "storage": { "max_kb": 256 } }));
        assert_eq!(with.storage_quota_bytes(), Some(256 * 1024));
        assert!(with.grants().contains(&"capability:storage".to_string()));

        let without = integration_with(json!({}));
        assert_eq!(without.storage_quota_bytes(), None);
        assert!(!without.grants().contains(&"capability:storage".to_string()));

        // No size given: the default quota applies.
        let default = integration_with(json!({ "storage": {} }));
        assert_eq!(
            default.storage_quota_bytes(),
            Some(i64::from(plugin_data::DEFAULT_QUOTA_KB) * 1024)
        );
    }

    #[test]
    fn only_integration_plugins_get_storage() {
        let mut payment: PluginManifest = serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "payment",
            "capabilities": { "storage": { "max_kb": 64 } }
        }))
        .unwrap();
        assert_eq!(payment.storage_quota_bytes(), None);
        assert!(!payment.grants().contains(&"capability:storage".to_string()));
        payment.capabilities = None;
    }

    #[test]
    fn storage_size_is_bounded() {
        for kb in [0, plugin_data::MAX_QUOTA_KB + 1] {
            let spec = CapabilitySpec { storage: Some(StorageSpec { max_kb: kb }), ..Default::default() };
            assert!(spec.validate().is_err(), "{kb}");
        }
        let ok = CapabilitySpec { storage: Some(StorageSpec { max_kb: 512 }), ..Default::default() };
        assert!(ok.validate().is_ok());
    }

    #[test]
    fn masks_and_restores_secrets() {
        let saved = json!({ "token": "abc", "sandbox": false });
        let masked = manifest().mask_secrets(saved.clone());
        assert_eq!(masked["token"], SECRET_MASK);
        assert_eq!(manifest().restore_secrets(masked, &saved), saved);
        let changed = manifest().restore_secrets(json!({ "token": "new" }), &saved);
        assert_eq!(changed["token"], "new");
        let unset = manifest().restore_secrets(json!({ "token": SECRET_MASK }), &json!({}));
        assert!(unset.get("token").is_none());
    }

    #[test]
    fn carry_config_never_exposes_old_secrets() {
        let mut next = manifest();
        next.config_schema.retain(|f| f.key != "token");
        let carried = manifest().carry_config(
            &json!({ "token": "abc", "sandbox": true }),
            &next,
            Some(&json!({ "sandbox": false, "legacy": 1 })),
        );
        assert_eq!(carried, json!({ "sandbox": true, "legacy": 1 }));
    }

    #[test]
    fn reports_missing_required_fields() {
        let missing = manifest().missing_required(&json!({ "token": " ", "sandbox": false }));
        assert_eq!(missing, vec!["token".to_string()]);
    }

    #[test]
    fn read_is_a_reviewed_grant_per_resource() {
        let m = integration_with(json!({ "read": ["carts", "carts"] }));
        assert_eq!(m.read_resources(), vec!["carts"]);
        assert!(m.grants().contains(&"capability:read:carts".to_string()));
        assert_eq!(m.host_function_names(), vec!["read_carts", "read_customer_cart"]);

        let none = integration_with(json!({}));
        assert!(none.read_resources().is_empty());
        assert!(none.host_function_names().is_empty());
    }

    #[test]
    fn each_read_kind_has_its_own_grant_and_function() {
        let carts = integration_with(json!({ "read": ["carts"] }));
        let all = integration_with(json!({ "read": ["carts", "orders", "products"] }));
        let added: Vec<String> =
            all.grants().into_iter().filter(|g| !carts.grants().contains(g)).collect();
        assert_eq!(added, vec!["capability:read:orders", "capability:read:products"]);
        assert_eq!(
            integration_with(json!({ "read": ["orders"] })).host_function_names(),
            vec!["read_orders"]
        );
        assert_eq!(
            integration_with(json!({ "read": ["products"] })).host_function_names(),
            vec!["read_products"]
        );
    }

    #[test]
    fn unknown_read_resource_is_refused() {
        let spec = CapabilitySpec { read: vec!["users".into()], ..Default::default() };
        assert!(spec.validate().is_err());
        let ok = CapabilitySpec { read: vec!["carts".into()], ..Default::default() };
        assert!(ok.validate().is_ok());
    }

    #[test]
    fn read_refuses_host_patterns() {
        let mut m = integration_with(json!({ "read": ["carts"] }));
        m.permissions = vec!["api.example.com".into()];
        assert!(check_read_hosts(&m).is_ok());
        m.permissions.push("*.example.com".into());
        assert!(check_read_hosts(&m).is_err());
        m.capabilities = None;
        assert!(check_read_hosts(&m).is_ok());
    }

    #[test]
    fn only_integration_plugins_get_read() {
        let payment: PluginManifest = serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "payment",
            "capabilities": { "read": ["carts"] }
        }))
        .unwrap();
        assert!(payment.read_resources().is_empty());
        assert!(payment.host_function_names().is_empty());
    }

    #[test]
    fn invoice_data_is_a_grant_of_its_own() {
        let plain: PluginManifest = serde_json::from_value(json!({
            "slug": "x", "name": "X", "version": "1", "type": "integration",
            "integration": { "events": ["order.paid"], "order_details": true }
        }))
        .unwrap();
        let mut invoice = plain.clone();
        invoice.integration.as_mut().unwrap().invoice_data = true;
        let added: Vec<String> =
            invoice.grants().into_iter().filter(|g| !plain.grants().contains(g)).collect();
        assert_eq!(added, vec!["data:invoice"]);
        assert!(invoice.reads_store_data() && !plain.reads_store_data());
        // Old manifests keep their content hash.
        assert!(serde_json::to_value(&plain).unwrap()["integration"].get("invoice_data").is_none());

        invoice.permissions = vec!["*.example.com".into()];
        assert!(check_read_hosts(&invoice).is_err());
    }

    #[test]
    fn panel_only_integration_is_valid() {
        let empty = IntegrationSpec::default();
        assert!(empty.validate(false).is_err());
        assert!(empty.validate(true).is_ok());
    }

    #[test]
    fn data_version_defaults_to_one_and_stays_out_of_old_manifests() {
        let m = integration_with(json!({ "storage": {} }));
        assert_eq!(m.data_version, 1);
        assert!(serde_json::to_value(&m).unwrap().get("data_version").is_none());
        assert!(!m.required_exports().contains(&"migrate"));
    }

    #[test]
    fn data_version_above_one_needs_migrate() {
        let mut m = integration_with(json!({ "storage": {} }));
        m.data_version = 2;
        assert!(m.required_exports().contains(&"migrate"));
        assert_eq!(serde_json::to_value(&m).unwrap()["data_version"], 2);
    }

    #[test]
    fn ai_manifest_requires_chat_export_and_defaults_to_ai_category() {
        use std::io::Write;
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("manifest.json", options).unwrap();
            let raw = json!({
                "slug": "openai-provider",
                "name": "OpenAI",
                "version": "0.1.0",
                "type": "ai",
                "permissions": ["api.openai.com"],
                "config_schema": [
                    { "key": "api_key", "label": "API Key", "type": "secret", "required": true },
                    { "key": "endpoint", "label": "Endpoint", "type": "text" }
                ]
            });
            zip.write_all(raw.to_string().as_bytes()).unwrap();
            zip.start_file("plugin.wasm", options).unwrap();
            zip.write_all(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).unwrap();
            zip.finish().unwrap();
        }

        let pkg = parse_plugin_zip(buf.into_inner()).unwrap();
        assert_eq!(pkg.manifest.plugin_type, "ai");
        assert_eq!(pkg.manifest.category, "ai");
        assert_eq!(required_exports("ai"), &["chat"]);
        assert_eq!(pkg.manifest.required_exports(), vec!["chat"]);

        let masked = pkg.manifest.mask_secrets(json!({
            "api_key": "sk-live-secret",
            "endpoint": "https://api.openai.com/v1"
        }));
        assert_eq!(masked["api_key"], SECRET_MASK);
        assert_eq!(masked["endpoint"], "https://api.openai.com/v1");
    }

    #[test]
    fn the_token_form_only_gives_out_a_public_setting_of_a_known_provider() {
        let base = json!({
            "slug": "mp", "name": "MP", "version": "0.1.0", "author": "x", "type": "payment",
            "permissions": [], "payment_methods": ["credit_card"],
            "card_token_form": { "provider": "mercadopago", "public_key_setting": "public_key" },
            "config_schema": [{ "key": "public_key", "label": "Public key", "type": "string" }]
        });
        let manifest: PluginManifest = serde_json::from_value(base.clone()).unwrap();
        assert!(check_card_token_form(&manifest).is_ok());
        assert_eq!(manifest.card_token_public_key(&json!({})), None);
        assert_eq!(
            manifest.card_token_public_key(&json!({ "public_key": " APP_USR-1 " })),
            Some(("mercadopago".to_string(), "APP_USR-1".to_string()))
        );
        let mut secret = base.clone();
        secret["config_schema"][0]["type"] = json!("password");
        assert!(check_card_token_form(&serde_json::from_value(secret).unwrap()).is_err());
        let mut other = base;
        other["card_token_form"]["provider"] = json!("evil");
        assert!(check_card_token_form(&serde_json::from_value(other).unwrap()).is_err());
    }
}
