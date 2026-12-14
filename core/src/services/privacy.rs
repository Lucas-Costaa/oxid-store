//! LGPD e GDPR: páginas legais, registro de consentimento, cópia dos dados e exclusão de conta.
//! Pedidos nunca são apagados (obrigação fiscal): os dados pessoais deles são removidos.

use chrono::Utc;
use loco_rs::{hash, prelude::*};
use sea_orm::{
    sea_query::Expr, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::{
    models::{
        audit_logs, cart_items, carts, consent_records, customer_addresses, customer_identities, domain_events,
        download_grants, email_outbox, legal_pages, order_items, order_messages, orders, password_resets, plugin_jobs, return_requests, subscriptions,
        trusted_devices,
        users::{self, PublicUser},
        webhook_deliveries,
    },
    services::{
        admin_login::random_token,
        after_sales,
        audit::{self, AuditActor},
        events::{self, DomainEventInput},
        marketing,
    },
};

pub const PAGE_SLUGS: [&str; 2] = ["privacy", "terms"];
const MAX_TITLE: usize = 150;
const MAX_CONTENT: usize = 100_000;
const DELETED_DOMAIN: &str = "@deleted.invalid";

/// The address an anonymized account is left with.
pub fn is_deleted_email(email: &str) -> bool {
    email.ends_with(DELETED_DOMAIN)
}
/// Um pedido nestes estados ainda precisa do endereço e do contato.
const OPEN_ORDERS: [&str; 4] = ["pending_payment", "paid", "processing", "shipped"];
/// O que sobra do endereço de um pedido anonimizado.
const KEPT_ADDRESS_KEYS: [&str; 7] = [
    "zip",
    "postal_code",
    "zipcode",
    "city",
    "state",
    "country",
    "country_code",
];

#[derive(Clone, Debug, Serialize)]
pub struct LegalPage {
    pub slug: String,
    pub title: String,
    pub content: String,
    pub updated_at: Option<chrono::DateTime<chrono::FixedOffset>>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct LegalPageInput {
    pub title: String,
    pub content: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ConsentInput {
    pub visitor_id: Uuid,
    pub analytics: bool,
    pub marketing: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct DeleteAccountInput {
    pub password: String,
}

fn check_slug(slug: &str) -> Result<()> {
    if PAGE_SLUGS.contains(&slug) {
        Ok(())
    } else {
        Err(Error::NotFound)
    }
}

async fn find_page(ctx: &AppContext, slug: &str) -> Result<Option<legal_pages::Model>> {
    Ok(legal_pages::Entity::find_by_id(slug.to_string())
        .one(&ctx.db)
        .await?)
}

fn page_dto(slug: &str, row: Option<legal_pages::Model>) -> LegalPage {
    match row {
        Some(row) => LegalPage {
            slug: row.slug,
            title: row.title,
            content: row.content,
            updated_at: Some(row.updated_at),
        },
        None => LegalPage {
            slug: slug.to_string(),
            title: String::new(),
            content: String::new(),
            updated_at: None,
        },
    }
}

/// Página publicada, ou `None` enquanto a loja não escrever o texto.
pub async fn published_page(ctx: &AppContext, slug: &str) -> Result<Option<LegalPage>> {
    check_slug(slug)?;
    Ok(find_page(ctx, slug)
        .await?
        .map(|row| page_dto(slug, Some(row))))
}

/// As duas páginas para o Admin, escritas ou não.
pub async fn all_pages(ctx: &AppContext) -> Result<Vec<LegalPage>> {
    let mut pages = Vec::new();
    for slug in PAGE_SLUGS {
        pages.push(page_dto(slug, find_page(ctx, slug).await?));
    }
    Ok(pages)
}

/// Grava a página. Texto vazio tira a página do ar.
pub async fn save_page(
    ctx: &AppContext,
    slug: &str,
    input: LegalPageInput,
    actor: &AuditActor,
) -> Result<LegalPage> {
    check_slug(slug)?;
    let title = input.title.trim().to_string();
    let content = input.content.replace("\r\n", "\n").trim().to_string();
    if title.chars().count() > MAX_TITLE || content.chars().count() > MAX_CONTENT {
        return Err(Error::BadRequest(format!(
            "title is limited to {MAX_TITLE} characters and content to {MAX_CONTENT}"
        )));
    }
    if !content.is_empty() && title.is_empty() {
        return Err(Error::BadRequest("title is required".to_string()));
    }

    let existing = find_page(ctx, slug).await?;
    let saved = if content.is_empty() {
        legal_pages::Entity::delete_by_id(slug.to_string())
            .exec(&ctx.db)
            .await?;
        None
    } else {
        let model = legal_pages::ActiveModel {
            slug: Set(slug.to_string()),
            title: Set(title),
            content: Set(content),
            updated_at: Set(Utc::now().fixed_offset()),
        };
        Some(match existing {
            Some(_) => model.update(&ctx.db).await?,
            None => model.insert(&ctx.db).await?,
        })
    };

    audit::record(
        &ctx.db,
        actor,
        "legal_page.save",
        "legal_page",
        slug,
        json!({ "published": saved.is_some() }),
    )
    .await?;
    Ok(page_dto(slug, saved))
}

/// Guarda a escolha de cookies. Sem endereço IP: o identificador é aleatório, criado no navegador.
pub async fn record_consent(
    ctx: &AppContext,
    input: ConsentInput,
    user: Option<&users::Model>,
) -> Result<()> {
    let version = find_page(ctx, "privacy")
        .await?
        .map(|p| p.updated_at.to_rfc3339());
    consent_records::ActiveModel {
        id: Set(Uuid::new_v4()),
        visitor_id: Set(input.visitor_id),
        user_id: Set(user.map(|u| u.id)),
        analytics: Set(input.analytics),
        marketing: Set(input.marketing),
        policy_version: Set(version),
        created_at: Set(Utc::now().fixed_offset()),
    }
    .insert(&ctx.db)
    .await?;
    Ok(())
}

/// Tudo o que a loja guarda sobre o cliente, em JSON.
pub async fn export(ctx: &AppContext, user: &users::Model) -> Result<Value> {
    let addresses = customer_addresses::Entity::find()
        .filter(customer_addresses::Column::CustomerId.eq(user.id))
        .all(&ctx.db)
        .await?;
    let rows = orders::Entity::find()
        .filter(orders::Column::CustomerId.eq(user.id))
        .order_by_asc(orders::Column::CreatedAt)
        .all(&ctx.db)
        .await?;
    let mut exported = Vec::new();
    for order in rows {
        let items = order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order.id))
            .all(&ctx.db)
            .await?;
        let messages = order_messages::Entity::find()
            .filter(order_messages::Column::OrderId.eq(order.id))
            .order_by_asc(order_messages::Column::CreatedAt)
            .all(&ctx.db)
            .await?;
        let after = after_sales::overview(ctx, order.id).await?.for_customer();
        let mut items = serde_json::to_value(items)?;
        // Dados internos da loja não são dados do cliente.
        events::sanitize_payload(&mut items);
        exported.push(json!({
            "order_number": order.order_number,
            "status": order.status,
            "created_at": order.created_at,
            "email": order.customer_email,
            "payer_name": order.customer_name,
            "payer_document": order.customer_document,
            "payment_method": order.payment_method,
            "subtotal_cents": order.subtotal_cents,
            "shipping_cents": order.shipping_cents,
            "discount_cents": order.discount_cents,
            "discount_code": order.discount_code,
            "total_cents": order.total_cents,
            "shipping_address": order.shipping_address,
            "items": items,
            "shipments": after.shipments,
            "returns": after.returns,
            "refunds": after.refunds,
            "invoice": super::invoices::of_order(&ctx.db, order.id).await?,
            "messages": messages
                .iter()
                .map(|m| json!({ "from_store": m.from_staff, "body": m.body, "created_at": m.created_at }))
                .collect::<Vec<_>>(),
        }));
    }
    let consents = consent_records::Entity::find()
        .filter(consent_records::Column::UserId.eq(user.id))
        .order_by_asc(consent_records::Column::CreatedAt)
        .all(&ctx.db)
        .await?;

    Ok(json!({
        "exported_at": Utc::now().to_rfc3339(),
        "profile": PublicUser::from(user.clone()),
        "addresses": addresses,
        "orders": exported,
        "consents": consents,
        "marketing_opt_in": {
            "current": marketing::status(&ctx.db, user.id).await?,
            "history": marketing::history(&ctx.db, user.id).await?,
        },
        "reviews": super::reviews::export_for_customer(ctx, user.id).await?,
    }))
}

fn anonymous_address(address: &Value) -> Value {
    let kept: Map<String, Value> = address
        .as_object()
        .map(|map| {
            map.iter()
                .filter(|(key, _)| KEPT_ADDRESS_KEYS.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    Value::Object(kept)
}

/// O próprio cliente apaga a conta, confirmando a senha.
pub async fn delete_account(
    ctx: &AppContext,
    user: users::Model,
    input: DeleteAccountInput,
) -> Result<()> {
    // 400 em vez de 401: o cliente continua autenticado.
    if !hash::verify_password(&input.password, &user.password_hash) {
        return Err(Error::BadRequest("password is incorrect".to_string()));
    }
    let actor = AuditActor {
        actor_type: "customer".to_string(),
        actor_id: Some(user.id.to_string()),
        actor_label: "deleted customer".to_string(),
        ip: None,
    };
    anonymize(ctx, user.id, &actor).await
}

/// Remove os dados pessoais de um cliente. Não há volta.
pub async fn anonymize(ctx: &AppContext, customer_id: Uuid, actor: &AuditActor) -> Result<()> {
    let password_hash = hash::hash_password(&random_token())?;
    let txn = ctx.db.begin().await?;
    let user = users::Entity::find_by_id(customer_id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if user.role != "customer" {
        return Err(Error::BadRequest(
            "only customer accounts can be deleted here".to_string(),
        ));
    }
    if user.email.ends_with(DELETED_DOMAIN) {
        return Err(Error::BadRequest("account already deleted".to_string()));
    }

    let rows = orders::Entity::find()
        .filter(orders::Column::CustomerId.eq(customer_id))
        .lock_exclusive()
        .all(&txn)
        .await?;
    if rows
        .iter()
        .any(|o| OPEN_ORDERS.contains(&o.status.as_str()))
    {
        return Err(Error::BadRequest(
            "there are orders in progress; delete the account after they are delivered or canceled"
                .to_string(),
        ));
    }

    let waiting = return_requests::Entity::find()
        .filter(return_requests::Column::OrderId.is_in(rows.iter().map(|o| o.id)))
        .filter(return_requests::Column::Status.is_in(after_sales::OPEN_RETURNS))
        .all(&txn)
        .await?;
    if !waiting.is_empty() {
        return Err(Error::BadRequest(
            "there are returns in progress; delete the account after they are closed".to_string(),
        ));
    }

    let email = user.email.clone();
    let order_ids: Vec<Uuid> = rows.iter().map(|o| o.id).collect();
    for order in rows {
        let address = anonymous_address(&order.shipping_address);
        let mut active: orders::ActiveModel = order.into();
        active.customer_email = Set(None);
        active.customer_name = Set(None);
        active.customer_document = Set(None);
        active.shipping_address = Set(address);
        active.payment_payload = Set(json!({}));
        active.updated_at = Set(Utc::now().fixed_offset());
        active.update(&txn).await?;
    }
    super::invoices::erase_links(&txn, &order_ids).await?;
    // Links already in the customer's hands stop working along with the account.
    download_grants::Entity::update_many()
        .col_expr(
            download_grants::Column::RevokedAt,
            Expr::value(Utc::now().fixed_offset()),
        )
        .filter(download_grants::Column::OrderId.is_in(order_ids.clone()))
        .filter(download_grants::Column::RevokedAt.is_null())
        .exec(&txn)
        .await?;
    return_requests::Entity::update_many()
        .col_expr(return_requests::Column::Reason, Expr::value(""))
        .col_expr(
            return_requests::Column::StoreNote,
            Expr::value(None::<String>),
        )
        .filter(return_requests::Column::OrderId.is_in(order_ids.clone()))
        .exec(&txn)
        .await?;
    order_messages::Entity::delete_many()
        .filter(order_messages::Column::OrderId.is_in(order_ids))
        .exec(&txn)
        .await?;

    let cart_ids: Vec<Uuid> = carts::Entity::find()
        .filter(carts::Column::CustomerId.eq(customer_id))
        .all(&txn)
        .await?
        .into_iter()
        .map(|c| c.id)
        .collect();
    cart_items::Entity::delete_many()
        .filter(cart_items::Column::CartId.is_in(cart_ids.clone()))
        .exec(&txn)
        .await?;
    carts::Entity::delete_many()
        .filter(carts::Column::Id.is_in(cart_ids))
        .exec(&txn)
        .await?;
    customer_addresses::Entity::delete_many()
        .filter(customer_addresses::Column::CustomerId.eq(customer_id))
        .exec(&txn)
        .await?;
    // Product reviews are personal text and photos: they go, rows now and files after the commit.
    let review_files = super::reviews::erase_for_customer(&txn, customer_id).await?;
    password_resets::Entity::delete_many()
        .filter(password_resets::Column::UserId.eq(customer_id))
        .exec(&txn)
        .await?;
    // A linked Google account must not sign in to the anonymized record again.
    customer_identities::Entity::delete_many()
        .filter(customer_identities::Column::CustomerId.eq(customer_id))
        .exec(&txn)
        .await?;
    trusted_devices::Entity::delete_many()
        .filter(trusted_devices::Column::UserId.eq(customer_id))
        .exec(&txn)
        .await?;
    email_outbox::Entity::delete_many()
        .filter(email_outbox::Column::Recipient.eq(&email))
        .exec(&txn)
        .await?;
    marketing::erase(&txn, customer_id, &email).await?;
    consent_records::Entity::update_many()
        .col_expr(consent_records::Column::UserId, Expr::value(None::<Uuid>))
        .filter(consent_records::Column::UserId.eq(customer_id))
        .exec(&txn)
        .await?;

    // Cópias do cadastro guardadas na fila de eventos e nos webhooks já montados.
    let event_ids: Vec<Uuid> = domain_events::Entity::find()
        .filter(domain_events::Column::EntityType.eq("customer"))
        .filter(domain_events::Column::EntityId.eq(customer_id))
        .all(&txn)
        .await?
        .into_iter()
        .map(|e| e.id)
        .collect();
    let blank = json!({ "id": customer_id, "anonymized": true });
    domain_events::Entity::update_many()
        .col_expr(domain_events::Column::Payload, Expr::value(blank.clone()))
        .filter(domain_events::Column::Id.is_in(event_ids.clone()))
        .exec(&txn)
        .await?;
    plugin_jobs::Entity::update_many()
        .col_expr(
            plugin_jobs::Column::Payload,
            Expr::value(json!({ "data": blank })),
        )
        .filter(plugin_jobs::Column::EventId.is_in(event_ids.clone()))
        .exec(&txn)
        .await?;
    let deliveries = webhook_deliveries::Entity::find()
        .filter(webhook_deliveries::Column::EventId.is_in(event_ids))
        .all(&txn)
        .await?;
    for delivery in deliveries {
        // O envelope continua válido para quem ainda vai receber a entrega.
        let mut payload = delivery.payload.clone();
        payload["data"] = blank.clone();
        let mut active: webhook_deliveries::ActiveModel = delivery.into();
        active.payload = Set(payload);
        active.response_body = Set(None);
        active.update(&txn).await?;
    }

    // A trilha de auditoria continua, sem os dados da pessoa.
    audit_logs::Entity::update_many()
        .col_expr(
            audit_logs::Column::ActorLabel,
            Expr::value("deleted customer"),
        )
        .col_expr(audit_logs::Column::Ip, Expr::value(None::<String>))
        .filter(audit_logs::Column::ActorId.eq(customer_id.to_string()))
        .exec(&txn)
        .await?;
    audit_logs::Entity::update_many()
        .col_expr(audit_logs::Column::Changes, Expr::value(json!({})))
        .filter(audit_logs::Column::EntityType.eq("customer"))
        .filter(audit_logs::Column::EntityId.eq(customer_id.to_string()))
        .exec(&txn)
        .await?;

    let next_version = user.token_version.wrapping_add(1);
    // No more charges, and the saved card token goes.
    subscriptions::Entity::update_many()
        .col_expr(subscriptions::Column::Status, Expr::value("canceled"))
        .col_expr(subscriptions::Column::CanceledAt, Expr::value(Utc::now().fixed_offset()))
        .col_expr(subscriptions::Column::SavedCardEncrypted, Expr::value(Option::<String>::None))
        .filter(subscriptions::Column::CustomerId.eq(customer_id))
        .filter(subscriptions::Column::Status.ne("canceled"))
        .exec(&txn)
        .await?;

    let mut active: users::ActiveModel = user.into();
    active.email = Set(format!("deleted-{}{DELETED_DOMAIN}", customer_id.simple()));
    active.name = Set("Deleted customer".to_string());
    active.document = Set(None);
    active.phone = Set(None);
    active.password_hash = Set(password_hash);
    active.is_active = Set(false);
    active.token_version = Set(next_version);
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&txn).await?;

    events::publish(
        &txn,
        DomainEventInput::new(
            events::CUSTOMER_DELETED,
            "customer",
            customer_id,
            json!({ "id": customer_id }),
        ),
    )
    .await?;
    audit::record(
        &txn,
        actor,
        "customer.anonymize",
        "customer",
        customer_id.to_string(),
        json!({}),
    )
    .await?;

    txn.commit().await?;
    super::reviews::delete_files(ctx, review_files).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anonymized_address_keeps_only_the_region() {
        let kept = anonymous_address(&json!({
            "recipient_name": "Ana", "street": "Rua A", "number": "1", "phone": "11",
            "zip": "01310-100", "city": "São Paulo", "state": "SP"
        }));
        assert_eq!(
            kept,
            json!({ "zip": "01310-100", "city": "São Paulo", "state": "SP" })
        );
        assert_eq!(anonymous_address(&json!("text")), json!({}));
    }
}
