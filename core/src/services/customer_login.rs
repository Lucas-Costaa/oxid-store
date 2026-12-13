//! Sign-in of customers with a code sent by e-mail, instead of (or besides) a password.
//!
//! Only customers: an address that belongs to an admin or operator never receives a code, and the
//! token issued here is a storefront token, refused by the Admin API.

use chrono::{Duration, Utc};
use loco_rs::{hash, prelude::*};
use rand::Rng;
use sea_orm::{
    sea_query::{Expr, ExprTrait},
    ColumnTrait, EntityTrait, QueryFilter, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    models::{
        customer_login_codes as codes,
        users::{self},
    },
    services::{
        audit::{self, AuditActor},
        auth::{self, AuthResponse},
        email_texts::{self, Language},
        mail, rate_limit, store_settings,
    },
};

const CODE_MINUTES: i64 = 10;
const MAX_CODE_ATTEMPTS: i32 = 5;

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct RequestCodeInput {
    pub email: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct VerifyCodeInput {
    pub challenge_id: Uuid,
    pub code: String,
    /// The customer ticked "I want to receive offers". Off when absent; `false` changes nothing.
    #[serde(default)]
    pub marketing_opt_in: bool,
}

/// The same answer whether or not the e-mail has an account.
#[derive(Clone, Debug, Serialize)]
pub struct CodeRequested {
    pub challenge_id: Uuid,
    pub expires_in: i64,
}

/// `password`, `both` or `code`. Without e-mail delivery nobody could get a
/// code, so the answer falls back to `password`.
pub async fn mode(ctx: &AppContext) -> Result<String> {
    let stored = store_settings::get_settings(ctx).await?.customer_login_mode;
    if stored != "password" && !crate::services::mail::is_configured(ctx).await? {
        return Ok("password".to_string());
    }
    Ok(stored)
}

/// With `code` mode the password sign-in and sign-up are closed.
pub async fn passwords_allowed(ctx: &AppContext) -> Result<bool> {
    Ok(mode(ctx).await? != "code")
}

fn new_code() -> String {
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000))
}

fn normalize_email(raw: &str) -> Result<String> {
    let email = raw.trim().to_lowercase();
    if email.len() > 254 || !email.contains('@') || email.contains(char::is_whitespace) {
        return Err(Error::BadRequest("invalid email address".to_string()));
    }
    Ok(email)
}

pub async fn request(
    ctx: &AppContext,
    input: RequestCodeInput,
    ip: Option<String>,
) -> Result<CodeRequested> {
    if mode(ctx).await? == "password" {
        return Err(Error::BadRequest("sign-in by code is not available".to_string()));
    }
    let email = normalize_email(&input.email)?;
    // What is returned when nothing is sent: it looks the same as a sent code.
    let answer = |id: Uuid| CodeRequested {
        challenge_id: id,
        expires_in: CODE_MINUTES * 60,
    };

    if rate_limit::is_blocked(rate_limit::CUSTOMER_CODE_EMAIL, &email) {
        return Ok(answer(Uuid::new_v4()));
    }
    rate_limit::record(rate_limit::CUSTOMER_CODE_EMAIL, &email);

    let existing = users::find_by_email(&ctx.db, &email).await?;
    if let Some(user) = &existing {
        if !user.is_active || user.role != "customer" {
            return Ok(answer(Uuid::new_v4()));
        }
    }

    let deliver = mail::is_configured(ctx).await?;
    let log = mail::secrets_in_log(ctx);
    if !deliver && !log {
        return Err(Error::BadRequest("sign-in by code is not available".to_string()));
    }

    let code = new_code();
    let now = Utc::now().fixed_offset();
    codes::Entity::update_many()
        .col_expr(codes::Column::ConsumedAt, Expr::value(Some(now)))
        .filter(codes::Column::Email.eq(email.clone()))
        .filter(codes::Column::ConsumedAt.is_null())
        .exec(&ctx.db)
        .await?;
    let challenge = codes::ActiveModel {
        id: Set(Uuid::new_v4()),
        email: Set(email.clone()),
        code_hash: Set(hash::hash_password(&code)?),
        attempts: Set(0),
        expires_at: Set((Utc::now() + Duration::minutes(CODE_MINUTES)).fixed_offset()),
        consumed_at: Set(None),
        created_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;

    if deliver {
        let store = store_settings::get_settings(ctx).await?;
        mail::enqueue(
            &ctx.db,
            email_texts::customer_sign_in_code(
                Language::from_locale(&store.default_locale),
                &store.store_name,
                &email,
                &code,
            ),
        )
        .await?;
    }
    if log {
        tracing::warn!(email = %email, "customer sign-in code: {code}");
    }
    tracing::info!(ip = ?ip, "customer sign-in code issued");

    Ok(answer(challenge.id))
}

pub async fn verify(
    ctx: &AppContext,
    input: VerifyCodeInput,
    ip: Option<String>,
) -> Result<AuthResponse> {
    if mode(ctx).await? == "password" {
        return Err(Error::BadRequest("sign-in by code is not available".to_string()));
    }
    let expired = || Error::BadRequest("the code expired, ask for a new one".to_string());
    let now = Utc::now().fixed_offset();

    // The attempt is counted before the code is checked, so parallel guesses cannot skip it.
    let counted = codes::Entity::update_many()
        .col_expr(
            codes::Column::Attempts,
            Expr::col(codes::Column::Attempts).add(1),
        )
        .filter(codes::Column::Id.eq(input.challenge_id))
        .filter(codes::Column::ConsumedAt.is_null())
        .filter(codes::Column::ExpiresAt.gt(now))
        .filter(codes::Column::Attempts.lt(MAX_CODE_ATTEMPTS))
        .exec(&ctx.db)
        .await?;
    if counted.rows_affected != 1 {
        return Err(expired());
    }
    let challenge = codes::Entity::find_by_id(input.challenge_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(expired)?;
    if !hash::verify_password(input.code.trim(), &challenge.code_hash) {
        return Err(Error::BadRequest("wrong code".to_string()));
    }

    let consumed = codes::Entity::update_many()
        .col_expr(codes::Column::ConsumedAt, Expr::value(Some(now)))
        .filter(codes::Column::Id.eq(challenge.id))
        .filter(codes::Column::ConsumedAt.is_null())
        .exec(&ctx.db)
        .await?;
    if consumed.rows_affected != 1 {
        return Err(expired());
    }

    // Owning the mailbox is the proof. A new address gets an account, with a password nobody knows.
    let mut opt_in_origin = crate::services::marketing::Origin::Account;
    let user = match users::find_by_email(&ctx.db, &challenge.email).await? {
        Some(user) => user,
        None => {
            opt_in_origin = crate::services::marketing::Origin::Signup;
            let name = challenge
                .email
                .split('@')
                .next()
                .unwrap_or("Cliente")
                .to_string();
            auth::create_user_with_role(
                ctx,
                name,
                challenge.email.clone(),
                auth::random_password(),
                "customer",
            )
            .await?
        }
    };
    if !user.is_active || user.role != "customer" {
        return Err(expired());
    }

    super::social_login::mark_email_verified(&ctx.db, user.id).await?;
    if input.marketing_opt_in {
        crate::services::marketing::record(&ctx.db, user.id, true, opt_in_origin, None).await?;
    }
    audit::record(
        &ctx.db,
        &AuditActor::customer(&user, ip),
        "auth.customer_code_verified",
        "user",
        user.id.to_string(),
        json!({}),
    )
    .await?;
    auth::customer_session(ctx, user)
}
