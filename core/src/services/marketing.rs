//! Aceite de marketing do cliente. Desligado por padrão, com data e origem de cada mudança; é o
//! que o `read_carts` usa. Não tem relação com a escolha de cookies.

use sea_orm::{ConnectionTrait, DatabaseBackend, DbErr, Statement};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where the choice was made.
#[derive(Clone, Copy, Debug)]
pub enum Origin {
    Signup,
    Checkout,
    Account,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Self::Signup => "signup",
            Self::Checkout => "checkout",
            Self::Account => "account",
        }
    }
}

/// The current choice. No date and no origin: the customer never chose.
#[derive(Clone, Debug, Default, Serialize)]
pub struct MarketingOptIn {
    pub opted_in: bool,
    pub origin: Option<String>,
    pub changed_at: Option<chrono::DateTime<chrono::FixedOffset>>,
}

/// One change, as the customer's data export carries it.
#[derive(Clone, Debug, Serialize)]
pub struct MarketingChange {
    pub opted_in: bool,
    pub origin: String,
    pub changed_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct MarketingOptInInput {
    pub opted_in: bool,
}

fn statement(sql: &str, values: Vec<sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, sql, values)
}

/// Records the choice of an account, only when it changes something.
pub async fn record(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
    opted_in: bool,
    origin: Origin,
    order_id: Option<Uuid>,
) -> std::result::Result<(), DbErr> {
    db.execute_raw(statement(
        "INSERT INTO marketing_opt_ins (id, customer_id, order_id, email, opted_in, origin) \
         SELECT $1, u.id, $3, lower(u.email), $4, $5 FROM users u \
         WHERE u.id = $2 AND u.role = 'customer' \
           AND $4 IS DISTINCT FROM COALESCE((SELECT m.opted_in FROM marketing_opt_ins m \
                 WHERE m.customer_id = u.id ORDER BY m.created_at DESC LIMIT 1), false)",
        vec![
            Uuid::new_v4().into(),
            customer_id.into(),
            order_id.into(),
            opted_in.into(),
            origin.as_str().into(),
        ],
    ))
    .await?;
    Ok(())
}

/// A guest who ticked the box at checkout. It stays with the order until the e-mail is proven:
/// typing an address is not owning it.
pub async fn record_guest(
    db: &impl ConnectionTrait,
    order_id: Uuid,
    email: &str,
) -> std::result::Result<(), DbErr> {
    db.execute_raw(statement(
        "INSERT INTO marketing_opt_ins (id, order_id, email, opted_in, origin) \
         VALUES ($1, $2, $3, true, $4)",
        vec![
            Uuid::new_v4().into(),
            order_id.into(),
            email.trim().to_lowercase().into(),
            Origin::Checkout.as_str().into(),
        ],
    ))
    .await?;
    Ok(())
}

/// Gives the account the choices of the guest orders that were just linked to it.
pub async fn claim_guest_choices(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
) -> std::result::Result<(), DbErr> {
    db.execute_raw(statement(
        "UPDATE marketing_opt_ins m SET customer_id = o.customer_id FROM orders o \
         WHERE m.order_id = o.id AND o.customer_id = $1 AND m.customer_id IS NULL",
        vec![customer_id.into()],
    ))
    .await?;
    Ok(())
}

/// Every change of the account, oldest first.
pub async fn history(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
) -> std::result::Result<Vec<MarketingChange>, DbErr> {
    db.query_all_raw(statement(
        "SELECT opted_in, origin, created_at FROM marketing_opt_ins \
         WHERE customer_id = $1 ORDER BY created_at",
        vec![customer_id.into()],
    ))
    .await?
    .into_iter()
    .map(|row| {
        Ok(MarketingChange {
            opted_in: row.try_get("", "opted_in")?,
            origin: row.try_get("", "origin")?,
            changed_at: row.try_get("", "created_at")?,
        })
    })
    .collect()
}

pub async fn status(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
) -> std::result::Result<MarketingOptIn, DbErr> {
    Ok(history(db, customer_id)
        .await?
        .pop()
        .map(|c| MarketingOptIn {
            opted_in: c.opted_in,
            origin: Some(c.origin),
            changed_at: Some(c.changed_at),
        })
        .unwrap_or_default())
}

/// Removes every trace of a customer's choices, with the guest rows of their address.
pub async fn erase(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
    email: &str,
) -> std::result::Result<(), DbErr> {
    db.execute_raw(statement(
        "DELETE FROM marketing_opt_ins WHERE customer_id = $1 \
         OR order_id IN (SELECT id FROM orders WHERE customer_id = $1) \
         OR (customer_id IS NULL AND email = lower($2))",
        vec![customer_id.into(), email.into()],
    ))
    .await?;
    Ok(())
}
