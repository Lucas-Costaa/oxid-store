//! Fila transacional de eventos de domínio (outbox) e contrato de assinantes.
//!
//! Todos os eventos são gravados na tabela `domain_events` dentro da mesma transação SQL
//! que efetuou a alteração de estado. Um despachante em background lê eventos pendentes
//! com `FOR UPDATE SKIP LOCKED` e os distribui para todos os `EventSubscriber` registrados
//! (hoje webhooks de saída; no futuro, plugins de integração).

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseTransaction, EntityTrait, Set, Statement,
    TransactionTrait,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::domain_events;

pub const ORDER_CREATED: &str = "order.created";
pub const ORDER_PAID: &str = "order.paid";
pub const ORDER_STATUS_CHANGED: &str = "order.status_changed";
pub const ORDER_CANCELED: &str = "order.canceled";
pub const STOCK_CHANGED: &str = "stock.changed";
pub const PRODUCT_CREATED: &str = "product.created";
pub const PRODUCT_UPDATED: &str = "product.updated";
pub const PRODUCT_DELETED: &str = "product.deleted";
pub const CUSTOMER_CREATED: &str = "customer.created";
pub const CUSTOMER_DELETED: &str = "customer.deleted";
pub const SHIPMENT_UPDATED: &str = "shipment.updated";
pub const RETURN_REQUESTED: &str = "return.requested";
pub const RETURN_UPDATED: &str = "return.updated";
pub const REFUND_UPDATED: &str = "refund.updated";
pub const DOWNLOAD_GRANTED: &str = "download.granted";
pub const DOWNLOAD_REVOKED: &str = "download.revoked";
pub const LICENSE_ASSIGNED: &str = "license.assigned";
pub const SUBSCRIPTION_CREATED: &str = "subscription.created";
pub const SUBSCRIPTION_RENEWED: &str = "subscription.renewed";
pub const SUBSCRIPTION_PAST_DUE: &str = "subscription.past_due";
pub const SUBSCRIPTION_CANCELED: &str = "subscription.canceled";
pub const INVOICE_UPDATED: &str = "invoice.updated";

pub const ALL_EVENT_TYPES: [&str; 22] = [
    ORDER_CREATED,
    ORDER_PAID,
    ORDER_STATUS_CHANGED,
    ORDER_CANCELED,
    STOCK_CHANGED,
    PRODUCT_CREATED,
    PRODUCT_UPDATED,
    PRODUCT_DELETED,
    CUSTOMER_CREATED,
    CUSTOMER_DELETED,
    SHIPMENT_UPDATED,
    RETURN_REQUESTED,
    RETURN_UPDATED,
    REFUND_UPDATED,
    DOWNLOAD_GRANTED,
    DOWNLOAD_REVOKED,
    LICENSE_ASSIGNED,
    SUBSCRIPTION_CREATED,
    SUBSCRIPTION_RENEWED,
    SUBSCRIPTION_PAST_DUE,
    SUBSCRIPTION_CANCELED,
    INVOICE_UPDATED,
];

/// Entrada estruturada para publicar um evento de domínio no outbox.
#[derive(Clone, Debug)]
pub struct DomainEventInput {
    pub event_type: &'static str,
    pub entity_type: &'static str,
    pub entity_id: Uuid,
    pub payload: Value,
}

impl DomainEventInput {
    pub fn new(
        event_type: &'static str,
        entity_type: &'static str,
        entity_id: Uuid,
        payload: Value,
    ) -> Self {
        Self {
            event_type,
            entity_type,
            entity_id,
            payload,
        }
    }
}

/// Contrato de assinante da fila de eventos de domínio.
/// Permite acoplar múltiplos tipos de consumidores (ex.: webhooks HTTP, plugins de integração)
/// sem alterar os produtores de eventos nos serviços de negócio.
#[async_trait]
pub trait EventSubscriber: Send + Sync {
    /// Identificador estável do tipo de assinante (ex.: `"outbound_webhooks"`).
    fn kind(&self) -> &'static str;

    /// Enfileira ou agenda o processamento do evento dentro da transação de fan-out.
    async fn on_event(
        &self,
        txn: &DatabaseTransaction,
        event: &domain_events::Model,
    ) -> Result<u64>;
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "cost_cents" | "unit_cost_cents" | "external_id"
    ) || lower.contains("password")
        || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("api_key")
        || lower.contains("apikey")
        || lower.contains("access_key")
        || lower.contains("private_key")
        || lower.contains("authorization")
        || lower.contains("cookie")
        || lower.contains("credential")
}

/// Remove recursivamente chaves sensíveis (senhas, tokens, segredos) antes da persistência ou envio.
pub fn sanitize_payload(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| !is_sensitive_key(k));
            for v in map.values_mut() {
                sanitize_payload(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                sanitize_payload(item);
            }
        }
        _ => {}
    }
}

/// Persiste o evento de domínio no outbox usando a mesma transação (ou conexão) da operação.
pub async fn publish<C: ConnectionTrait>(
    conn: &C,
    mut event: DomainEventInput,
) -> Result<domain_events::Model> {
    sanitize_payload(&mut event.payload);
    let now = Utc::now().fixed_offset();

    let model = domain_events::ActiveModel {
        id: Set(Uuid::new_v4()),
        event_type: Set(event.event_type.to_string()),
        entity_type: Set(event.entity_type.to_string()),
        entity_id: Set(event.entity_id),
        payload: Set(event.payload),
        processed_at: Set(None),
        created_at: Set(now),
    }
    .insert(conn)
    .await?;

    Ok(model)
}

/// Monta o envelope padrão entregue aos assinantes (inclui `id` do evento para idempotência).
pub fn build_envelope(event: &domain_events::Model) -> Value {
    let mut data = event.payload.clone();
    sanitize_payload(&mut data);
    json!({
        "id": event.id,
        "type": event.event_type,
        "entity_type": event.entity_type,
        "entity_id": event.entity_id,
        "created_at": event.created_at.to_rfc3339(),
        "data": data,
    })
}

/// Consome um lote de eventos pendentes do outbox usando `FOR UPDATE SKIP LOCKED`
/// e realiza o fan-out atômico para todos os assinantes registrados.
pub async fn fanout_pending_events(
    ctx: &AppContext,
    subscribers: &[Arc<dyn EventSubscriber>],
    batch_size: i64,
) -> Result<u64> {
    let txn = ctx.db.begin().await?;

    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        r#"
        SELECT id, event_type, entity_type, entity_id, payload, processed_at, created_at
        FROM domain_events
        WHERE processed_at IS NULL
        ORDER BY created_at ASC, id ASC
        LIMIT $1
        FOR UPDATE SKIP LOCKED
        "#,
        vec![batch_size.max(1).into()],
    );

    let events = domain_events::Entity::find()
        .from_raw_sql(stmt)
        .all(&txn)
        .await?;

    if events.is_empty() {
        txn.commit().await?;
        return Ok(0);
    }

    let now = Utc::now().fixed_offset();
    let count = events.len() as u64;

    for event in events {
        for sub in subscribers {
            if let Err(err) = sub.on_event(&txn, &event).await {
                tracing::error!(
                    subscriber = sub.kind(),
                    event_id = %event.id,
                    event_type = %event.event_type,
                    error = %err,
                    "failed to fan out domain event to subscriber"
                );
                return Err(err);
            }
        }

        let mut active: domain_events::ActiveModel = event.into();
        active.processed_at = Set(Some(now));
        active.update(&txn).await?;
    }

    txn.commit().await?;
    Ok(count)
}

/// Verifica se um nome de evento é válido para assinatura (`"*"` ou um evento de domínio conhecido).
pub fn is_valid_subscription_event(event: &str) -> bool {
    event == "*" || ALL_EVENT_TYPES.contains(&event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_payload_strips_sensitive_fields_recursively() {
        let mut payload = json!({
            "id": "123",
            "email": "buyer@example.com",
            "password_hash": "$argon2id$secret",
            "token": "jwt.token.here",
            "token_version": 2,
            "nested": {
                "signing_secret": "whsec_123",
                "api_key": "sk_live_abc",
                "safe_field": "ok"
            },
            "list": [
                { "authorization": "Bearer xyz", "sku": "SKU-1" }
            ]
        });

        sanitize_payload(&mut payload);

        assert_eq!(payload["id"], "123");
        assert_eq!(payload["email"], "buyer@example.com");
        assert!(payload.get("password_hash").is_none());
        assert!(payload.get("token").is_none());
        assert!(payload.get("token_version").is_none());
        assert!(payload["nested"].get("signing_secret").is_none());
        assert!(payload["nested"].get("api_key").is_none());
        assert_eq!(payload["nested"]["safe_field"], "ok");
        assert!(payload["list"][0].get("authorization").is_none());
        assert_eq!(payload["list"][0]["sku"], "SKU-1");
    }

    #[test]
    fn sanitize_payload_strips_cost_and_external_id_fields() {
        let mut payload = json!({
            "id": "ord-1",
            "external_id": "ERP-ORD-1",
            "brand": "Acme",
            "ncm": "84713012",
            "items": [
                {
                    "sku": "SKU-1",
                    "unit_price_cents": 9990,
                    "cost_cents": 4000,
                    "unit_cost_cents": 4000,
                    "external_id": "ERP-VAR-1"
                }
            ]
        });

        sanitize_payload(&mut payload);

        assert!(payload.get("external_id").is_none());
        assert_eq!(payload["brand"], "Acme");
        assert_eq!(payload["ncm"], "84713012");
        assert!(payload["items"][0].get("cost_cents").is_none());
        assert!(payload["items"][0].get("unit_cost_cents").is_none());
        assert!(payload["items"][0].get("external_id").is_none());
        assert_eq!(payload["items"][0]["unit_price_cents"], 9990);
    }

    #[test]
    fn validates_known_events_and_wildcard() {
        assert!(is_valid_subscription_event("*"));
        for ev in ALL_EVENT_TYPES {
            assert!(is_valid_subscription_event(ev), "{ev} should be valid");
        }
        assert!(!is_valid_subscription_event("unknown.event"));
        assert!(!is_valid_subscription_event(""));
    }
}
