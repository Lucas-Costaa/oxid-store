use std::collections::HashMap;

use async_trait::async_trait;
use loco_rs::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Card details typed in the checkout, handed to a payment plugin only while it creates the charge.
/// The core never stores them, never logs them and keeps them out of the audit log; `Debug` hides
/// every field so a stray `{:?}` cannot leak them.
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CardData {
    pub holder_name: String,
    pub number: String,
    pub expiry_month: String,
    pub expiry_year: String,
    pub cvv: String,
    /// The card holder's address, asked in the checkout when the order has no delivery address (a
    /// digital order). It wins over the delivery address.
    #[serde(default)]
    pub billing_zip: Option<String>,
    #[serde(default)]
    pub billing_number: Option<String>,
    #[serde(default)]
    pub billing_phone: Option<String>,
}

impl std::fmt::Debug for CardData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CardData(hidden)")
    }
}

/// The one-time token the gateway's script made from the card typed in the browser.
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GatewayCard {
    pub token: String,
    /// The gateway's name for the brand (`visa`, `master`, `elo`...).
    pub brand: String,
}

impl std::fmt::Debug for GatewayCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GatewayCard(hidden)")
    }
}

/// Where the payer lives, for gateways that ask for it with a card (zip code, street number, phone).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PayerAddress {
    pub zip: Option<String>,
    pub number: Option<String>,
    pub phone: Option<String>,
    /// The rest of the delivery address, only for plugins with `requires_address`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub street: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

/// A gateway's stand-in for a card, used to charge a subscription again. Not logged.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CardToken(pub String);

impl std::fmt::Debug for CardToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CardToken(hidden)")
    }
}

fn one_installment() -> u8 {
    1
}

/// Contexto owned do pedido passado aos plugins de pagamento.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OrderPaymentContext {
    pub order_id: Uuid,
    pub order_number: String,
    /// What to charge, installment fee included.
    pub total_cents: i64,
    /// Card installments chosen (1 = in full). Older plugins ignore it. The fee was worked out by the
    /// core and is already inside `total_cents`: the plugin charges `total_cents` split in this many.
    #[serde(default = "one_installment")]
    pub installments: u8,
    /// The part of `total_cents` that is the installment fee, for the plugin's records.
    #[serde(default)]
    pub installment_fee_cents: i64,
    pub currency: String,
    pub customer_email: Option<String>,
    /// Who pays. `customer_document` is a valid CPF or CNPJ, digits only; both are `None` unless the
    /// plugin declared `requires_document`.
    #[serde(default)]
    pub customer_name: Option<String>,
    #[serde(default)]
    pub customer_document: Option<String>,
    /// One of the manifest's `payment_methods`, when the plugin declares any.
    #[serde(default)]
    pub payment_method: Option<String>,
    /// Today, `YYYY-MM-DD` (a plugin has no clock), for due dates.
    #[serde(default)]
    pub today: String,
    /// Only for a plugin whose `card_form` is on and a `credit_card` payment: the card the customer
    /// typed, already checked. Never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<CardData>,
    /// Only for a plugin with `card_token_form` and a `credit_card` payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway_card: Option<GatewayCard>,
    /// The customer's own address (not the store's), as the gateway wants it with a card payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer_address: Option<PayerAddress>,
    /// The customer agreed to be charged again: return `card_token` if the gateway gives one.
    #[serde(default)]
    pub save_card: bool,
    /// A renewal: charge this saved card. There is no `card` and nobody is at the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_token: Option<CardToken>,
}

/// Retorno padronizado de um gateway de pagamento (Pix QR Code, URL checkout, etc.).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PaymentIntent {
    pub external_id: String,
    pub status: String,
    pub payload: Value,
    /// Only when `save_card` was asked. Kept encrypted on the subscription, never in `payload`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_token: Option<CardToken>,
}

/// Resultado normalizado de um webhook processado por um plugin de pagamento.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebhookResult {
    pub external_id: String,
    pub action: WebhookAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookAction {
    MarkPaid,
    MarkCanceled,
    /// The gateway returned the money (a refund made in its own panel, for example).
    Refunded,
    /// The customer disputed the charge with the card issuer. The money is not lost yet.
    ChargebackOpened,
    Ignore,
}

/// Contrato de gateway de pagamento (implementado por providers nativos e, na Fase 5, por plugins Extism/Wasm).
#[async_trait]
pub trait PaymentProvider: Send + Sync {
    fn slug(&self) -> &'static str;

    async fn create_payment(
        &self,
        order_ctx: OrderPaymentContext,
        config: Value,
    ) -> Result<PaymentIntent>;

    async fn handle_webhook(
        &self,
        headers: HashMap<String, String>,
        body: Vec<u8>,
        config: Value,
    ) -> Result<WebhookResult>;
}

/// Simplified item for shipping quotes.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ShippingItem {
    pub sku: String,
    pub quantity: i32,
    pub weight_grams: i32,
}

/// Cotação retornada por um provider de frete.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShippingRate {
    pub service_code: String,
    pub service_name: String,
    pub price_cents: i64,
    pub estimated_days: i32,
}

/// Contrato de cálculo de frete (pronto para plugins Wasm na Fase 5).
#[async_trait]
pub trait ShippingProvider: Send + Sync {
    fn slug(&self) -> &'static str;

    async fn calculate_rates(
        &self,
        origin_zip: String,
        dest_zip: String,
        items: Vec<ShippingItem>,
        config: Value,
    ) -> Result<Vec<ShippingRate>>;
}

/// Endereço devolvido por um plugin do tipo `address` a partir do código postal.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AddressLookup {
    pub zip: String,
    pub street: String,
    #[serde(default)]
    pub complement: String,
    pub neighborhood: String,
    pub city: String,
    pub state: String,
}

/// Resultado de upload de mídia em um StorageProvider (local ou S3/R2/MinIO via Wasm).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredObject {
    pub key: String,
    pub url: String,
}

/// Contrato de armazenamento de mídia (implementado por `local-storage` e plugins Wasm como `s3-storage`).
#[async_trait]
pub trait StorageProvider: Send + Sync {
    fn slug(&self) -> &'static str;

    async fn upload(
        &self,
        key: String,
        content_type: String,
        bytes: Vec<u8>,
        config: Value,
    ) -> Result<StoredObject>;

    async fn delete(&self, key: String, config: Value) -> Result<()>;
}

/// Speaker of a message exchanged with an `ai` plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiRole {
    User,
    Assistant,
    Tool,
}

/// Reason why the model stopped generating a reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiStopReason {
    End,
    ToolUse,
    MaxTokens,
}

/// Store tool description passed to an `ai` plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Tool invocation requested by the model inside an assistant message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AiToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// One conversation turn sent to or returned by an `ai` plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AiMessage {
    pub role: AiRole,
    #[serde(default)]
    pub content: String,
    /// Tool calls requested by the model. Present only on `assistant` messages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<AiToolCall>,
    /// Identifier of the tool call this message answers. Present only on `tool` messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Anything the provider needs back on later turns. The core and the Admin only carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_data: Option<Value>,
}

/// Token counts reported by the AI provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
}

/// Input sent by the core to an `ai` plugin's `chat` export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiChatInput {
    /// Decrypted plugin configuration, including the owner's API key.
    #[serde(default)]
    pub config: Value,
    /// System prompt guiding the model.
    #[serde(default)]
    pub system: String,
    /// Conversation history in chronological order.
    pub messages: Vec<AiMessage>,
    /// Store tools available to the model for this turn.
    #[serde(default)]
    pub tools: Vec<AiTool>,
    /// Maximum number of output tokens to generate.
    pub max_tokens: u32,
}

/// Output returned by an `ai` plugin's `chat` export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiChatOutput {
    /// Assistant reply containing text, tool calls, or both.
    pub message: AiMessage,
    /// Why generation stopped (`end`, `tool_use`, or `max_tokens`).
    pub stop: AiStopReason,
    /// Token usage reported by the provider.
    #[serde(default)]
    pub usage: AiUsage,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ai_chat_input_and_output_round_trip_with_tool_calls() {
        let input = AiChatInput {
            config: json!({ "api_key": "sk-test", "model": "example-model" }),
            system: "You help manage the store.".to_string(),
            messages: vec![
                AiMessage {
                    role: AiRole::User,
                    content: "How many orders do we have?".to_string(),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                    provider_data: None,
                },
                AiMessage {
                    role: AiRole::Assistant,
                    content: String::new(),
                    tool_calls: vec![AiToolCall {
                        id: "call_1".to_string(),
                        name: "get_dashboard_stats".to_string(),
                        arguments: json!({}),
                    }],
                    tool_call_id: None,
                    provider_data: None,
                },
                AiMessage {
                    role: AiRole::Tool,
                    content: "{\"total_orders\":12}".to_string(),
                    tool_calls: Vec::new(),
                    tool_call_id: Some("call_1".to_string()),
                    provider_data: None,
                },
            ],
            tools: vec![AiTool {
                name: "get_dashboard_stats".to_string(),
                description: "Returns current store metrics.".to_string(),
                input_schema: json!({ "type": "object", "properties": {} }),
            }],
            max_tokens: 512,
        };

        let encoded = serde_json::to_value(&input).unwrap();
        assert_eq!(encoded["messages"][0]["role"], "user");
        assert!(encoded["messages"][0].get("tool_calls").is_none());
        assert!(encoded["messages"][0].get("tool_call_id").is_none());
        assert_eq!(encoded["messages"][1]["role"], "assistant");
        assert_eq!(encoded["messages"][1]["tool_calls"][0]["id"], "call_1");
        assert_eq!(encoded["messages"][2]["role"], "tool");
        assert_eq!(encoded["messages"][2]["tool_call_id"], "call_1");

        let decoded: AiChatInput = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, input);

        let output = AiChatOutput {
            message: AiMessage {
                role: AiRole::Assistant,
                content: "Checking orders now.".to_string(),
                tool_calls: vec![AiToolCall {
                    id: "call_2".to_string(),
                    name: "list_orders".to_string(),
                    arguments: json!({ "page": 1 }),
                }],
                tool_call_id: None,
                provider_data: None,
            },
            stop: AiStopReason::ToolUse,
            usage: AiUsage {
                input_tokens: 120,
                output_tokens: 45,
            },
        };

        let encoded_out = serde_json::to_value(&output).unwrap();
        assert_eq!(encoded_out["stop"], "tool_use");
        assert_eq!(encoded_out["usage"]["input_tokens"], 120);
        assert_eq!(encoded_out["usage"]["output_tokens"], 45);
        let decoded_out: AiChatOutput = serde_json::from_value(encoded_out).unwrap();
        assert_eq!(decoded_out, output);
    }
}
