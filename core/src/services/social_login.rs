//! "Sign in with Google" for customers (OpenID Connect, authorization code with PKCE).
//!
//! The store never trusts what the browser says: `start` keeps the `state`, PKCE verifier and
//! `nonce` here, the `callback` takes them back (once), and the `id_token` is checked in
//! [`oidc`]. The session token never goes into a URL: the browser is sent back to the theme with
//! a `login_code` that lives for a minute and is traded once at `exchange`.
//!
//! The client secret is pasted into the Admin, stored encrypted and never returned by any API.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use chrono::{Duration as ChronoDuration, Utc};
use loco_rs::{environment::Environment, prelude::*};
use sea_orm::{ConnectionTrait, DatabaseBackend, EntityTrait, QueryFilter, Set, Statement};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::{customer_identities as identities, social_logins, users},
    plugins::crypto,
    services::{
        audit::{self, AuditActor},
        auth::{self, AuthResponse},
        oidc::{self, Expect, Identity, IdTokenError, Jwk, Resolution},
        seo,
    },
};

pub const GOOGLE: &str = "google";

const STATE_MINUTES: i64 = 10;
const LOGIN_CODE_SECONDS: i64 = 60;
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const JWKS_TTL: Duration = Duration::from_secs(3600);
/// A key that is not in the cached set may mean the provider rotated: fetch again, but no more
/// often than this.
const JWKS_MIN_REFRESH: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: u64 = 1_000_000;

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
/// Only the test harness sets this, and only outside production (see [`endpoints_for`]).
const TEST_OVERRIDE_ENV: &str = "SOCIAL_LOGIN_TEST_OIDC_URL";

const NOT_AVAILABLE: &str = "sign-in with Google is not available";
const FAILED: &str = "login_failed";

// --- settings -------------------------------------------------------------------------------

/// What the Admin sees. The client secret is write-only: only `has_secret` says it is saved.
#[derive(Clone, Debug, Serialize)]
pub struct SocialLoginView {
    pub provider: String,
    pub enabled: bool,
    pub client_id: Option<String>,
    pub has_secret: bool,
    /// Enabled and complete: the button is offered to customers.
    pub ready: bool,
    /// The address to register at the provider as the redirect URI.
    pub redirect_uri: String,
}

#[derive(Clone, Deserialize, schemars::JsonSchema)]
pub struct UpdateSocialLoginInput {
    pub enabled: bool,
    pub client_id: Option<String>,
    /// Write-only. Empty or missing keeps the saved secret.
    pub client_secret: Option<String>,
}

fn check_provider(provider: &str) -> Result<()> {
    if provider == GOOGLE {
        Ok(())
    } else {
        Err(Error::NotFound)
    }
}

pub fn redirect_uri(ctx: &AppContext, provider: &str) -> String {
    format!("{}/api/v1/storefront/auth/{provider}/callback", seo::public_url(ctx))
}

fn clean(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn is_ready(row: &social_logins::Model) -> bool {
    row.enabled
        && row.client_id.as_deref().is_some_and(|id| !id.is_empty())
        && row.client_secret_encrypted.as_deref().is_some_and(|s| !s.is_empty())
}

async fn load(ctx: &AppContext, provider: &str) -> Result<Option<social_logins::Model>> {
    Ok(social_logins::Entity::find_by_id(provider.to_string()).one(&ctx.db).await?)
}

fn view(ctx: &AppContext, provider: &str, row: Option<&social_logins::Model>) -> SocialLoginView {
    SocialLoginView {
        provider: provider.to_string(),
        enabled: row.is_some_and(|r| r.enabled),
        client_id: row.and_then(|r| r.client_id.clone()),
        has_secret: row.is_some_and(|r| r.client_secret_encrypted.is_some()),
        ready: row.is_some_and(is_ready),
        redirect_uri: redirect_uri(ctx, provider),
    }
}

pub async fn get_view(ctx: &AppContext, provider: &str) -> Result<SocialLoginView> {
    check_provider(provider)?;
    Ok(view(ctx, provider, load(ctx, provider).await?.as_ref()))
}

/// The providers a theme may offer: enabled, with client id and secret.
pub async fn public_providers(ctx: &AppContext) -> Result<Vec<String>> {
    let rows = social_logins::Entity::find().all(&ctx.db).await?;
    let mut list: Vec<String> = rows
        .iter()
        .filter(|row| row.provider == GOOGLE && is_ready(row))
        .map(|row| row.provider.clone())
        .collect();
    list.sort();
    Ok(list)
}

async fn save(
    ctx: &AppContext,
    provider: &str,
    enabled: bool,
    client_id: Option<String>,
    secret: Option<String>,
    actor: &AuditActor,
) -> Result<SocialLoginView> {
    let saved = load(ctx, provider).await?;
    let secret_changed = secret.is_some();
    let secret_encrypted = match secret {
        Some(secret) => Some(crypto::encrypt_config(&json!({ "client_secret": secret }))?),
        None => saved.as_ref().and_then(|row| row.client_secret_encrypted.clone()),
    };
    if enabled && (client_id.is_none() || secret_encrypted.is_none()) {
        return Err(Error::BadRequest(
            "client_id and client_secret are required to turn this sign-in on".to_string(),
        ));
    }
    let model = social_logins::ActiveModel {
        provider: Set(provider.to_string()),
        enabled: Set(enabled),
        client_id: Set(client_id.clone()),
        client_secret_encrypted: Set(secret_encrypted),
        updated_at: Set(Utc::now().fixed_offset()),
    };
    let row = if saved.is_some() {
        model.update(&ctx.db).await?
    } else {
        model.insert(&ctx.db).await?
    };
    // The secret is never written to the log: only whether it changed.
    audit::record(
        &ctx.db,
        actor,
        "social_login.settings_update",
        "social_login",
        provider.to_string(),
        json!({ "provider": provider, "enabled": enabled, "client_id": client_id, "secret_changed": secret_changed }),
    )
    .await?;
    Ok(view(ctx, provider, Some(&row)))
}

pub async fn update(
    ctx: &AppContext,
    provider: &str,
    input: UpdateSocialLoginInput,
    actor: &AuditActor,
) -> Result<SocialLoginView> {
    check_provider(provider)?;
    let bad = |message: &str| Error::BadRequest(message.to_string());
    let client_id = clean(input.client_id);
    if client_id
        .as_deref()
        .is_some_and(|id| id.len() > 255 || id.chars().any(|c| c.is_whitespace() || c.is_control()))
    {
        return Err(bad("client_id is not valid"));
    }
    let secret = clean(input.client_secret);
    if secret.as_deref().is_some_and(|s| s.len() > 512 || s.chars().any(char::is_control)) {
        return Err(bad("client_secret is not valid"));
    }
    save(ctx, provider, input.enabled, client_id, secret, actor).await
}

/// Only the switch: used by the MCP, which can neither read nor set the client secret.
pub async fn set_enabled(
    ctx: &AppContext,
    provider: &str,
    enabled: bool,
    actor: &AuditActor,
) -> Result<SocialLoginView> {
    check_provider(provider)?;
    let saved = load(ctx, provider).await?;
    let client_id = saved.as_ref().and_then(|row| row.client_id.clone());
    save(ctx, provider, enabled, client_id, None, actor).await
}

async fn credentials(ctx: &AppContext, provider: &str) -> Result<(String, String)> {
    let not_available = || Error::BadRequest(NOT_AVAILABLE.to_string());
    let row = load(ctx, provider).await?.filter(is_ready).ok_or_else(not_available)?;
    let secret = crypto::decrypt_config(row.client_secret_encrypted.as_deref().unwrap_or_default())?
        .get("client_secret")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(not_available)?;
    Ok((row.client_id.unwrap_or_default(), secret))
}

// --- provider addresses ---------------------------------------------------------------------

struct Endpoints {
    auth_url: String,
    token_url: String,
    jwks_url: String,
    issuers: Vec<String>,
}

/// Google's fixed addresses. The override exists for the test harness only: it is read only when
/// `production` is false, and nothing in the Admin or the API can set it, so a setting can never
/// point the server at an address of the attacker's choosing.
fn endpoints_for(production: bool, test_base: Option<&str>) -> Endpoints {
    match test_base.map(|base| base.trim().trim_end_matches('/')).filter(|base| !production && !base.is_empty()) {
        Some(base) => Endpoints {
            auth_url: format!("{base}/authorize"),
            token_url: format!("{base}/token"),
            jwks_url: format!("{base}/jwks"),
            issuers: vec![base.to_string()],
        },
        None => Endpoints {
            auth_url: GOOGLE_AUTH_URL.to_string(),
            token_url: GOOGLE_TOKEN_URL.to_string(),
            jwks_url: GOOGLE_JWKS_URL.to_string(),
            issuers: vec!["https://accounts.google.com".to_string(), "accounts.google.com".to_string()],
        },
    }
}

fn endpoints(ctx: &AppContext) -> Endpoints {
    let production = matches!(ctx.environment, Environment::Production);
    endpoints_for(production, std::env::var(TEST_OVERRIDE_ENV).ok().as_deref())
}

/// Where a sign-in may send the browser back to: the store itself and the front ends the owner
/// already trusts for CORS (`CORS_ALLOW_ORIGINS`).
fn trusted_origins(ctx: &AppContext) -> Vec<String> {
    let mut origins = vec![seo::public_url(ctx)];
    if let Some(cors) = &ctx.config.server.middlewares.cors {
        origins.extend(cors.allow_origins.iter().cloned());
    }
    origins
}

// --- start ----------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub struct Started {
    pub authorization_url: String,
}

fn statement(sql: &str, values: Vec<sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, sql, values)
}

/// Expired states and login codes are removed whenever a new one is made.
async fn purge_expired(ctx: &AppContext) -> Result<()> {
    ctx.db
        .execute_raw(statement("DELETE FROM social_login_states WHERE expires_at < now()", vec![]))
        .await?;
    ctx.db
        .execute_raw(statement("DELETE FROM social_login_codes WHERE expires_at < now()", vec![]))
        .await?;
    Ok(())
}

/// Begins a sign-in: remembers state, PKCE verifier and nonce, and returns Google's address.
pub async fn start(
    ctx: &AppContext,
    provider: &str,
    return_to: Option<&str>,
    binding: Option<&str>,
) -> Result<Started> {
    check_provider(provider)?;
    let binding = binding
        .filter(|b| oidc::valid_binding(b))
        .ok_or_else(|| Error::BadRequest("binding is required: 32 to 128 URL-safe characters".to_string()))?;
    let (client_id, _) = credentials(ctx, provider).await?;
    let target = match return_to.map(str::trim).filter(|v| !v.is_empty()) {
        Some(raw) => oidc::allowed_return_to(raw, &trusted_origins(ctx))
            .ok_or_else(|| Error::BadRequest("return_to is not an address of this store".to_string()))?,
        None => seo::public_url(ctx),
    };

    purge_expired(ctx).await?;
    let (state, verifier, nonce) = (oidc::random_token(), oidc::random_token(), oidc::random_token());
    let expires = (Utc::now() + ChronoDuration::minutes(STATE_MINUTES)).fixed_offset();
    ctx.db
        .execute_raw(statement(
            "INSERT INTO social_login_states (state_hash, provider, code_verifier, nonce, return_to, expires_at, binding_hash)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            vec![
                oidc::hash_token(&state).into(),
                provider.into(),
                verifier.clone().into(),
                nonce.clone().into(),
                target.into(),
                expires.into(),
                oidc::hash_token(binding).into(),
            ],
        ))
        .await?;

    let query = [
        ("client_id", client_id),
        ("redirect_uri", redirect_uri(ctx, provider)),
        ("response_type", "code".to_string()),
        ("scope", "openid email profile".to_string()),
        ("state", state),
        ("nonce", nonce),
        ("code_challenge", oidc::pkce_challenge(&verifier)),
        ("code_challenge_method", "S256".to_string()),
    ]
    .iter()
    .map(|(key, value)| format!("{key}={}", oidc::url_encode(value)))
    .collect::<Vec<_>>()
    .join("&");
    Ok(Started {
        authorization_url: format!("{}?{query}", endpoints(ctx).auth_url),
    })
}

// --- callback -------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

struct PendingState {
    code_verifier: String,
    nonce: String,
    return_to: String,
    binding_hash: Option<String>,
}

/// Takes the state back. It can be taken once, and only before it expires.
async fn take_state(ctx: &AppContext, provider: &str, state: &str) -> Result<Option<PendingState>> {
    let row = ctx
        .db
        .query_one_raw(statement(
            "DELETE FROM social_login_states
              WHERE state_hash = $1 AND provider = $2 AND expires_at > now()
          RETURNING code_verifier, nonce, return_to, binding_hash",
            vec![oidc::hash_token(state).into(), provider.into()],
        ))
        .await?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(PendingState {
        code_verifier: row.try_get("", "code_verifier")?,
        nonce: row.try_get("", "nonce")?,
        return_to: row.try_get("", "return_to")?,
        binding_hash: row.try_get("", "binding_hash")?,
    }))
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(HTTP_TIMEOUT))
        .max_redirects(0)
        .build()
        .into()
}

fn read_json(response: &mut ureq::http::Response<ureq::Body>) -> Result<Value> {
    response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_json::<Value>()
        .map_err(|e| Error::string(&format!("provider answer is not valid JSON: {e}")))
}

async fn fetch_id_token(
    endpoints_token_url: String,
    client_id: String,
    client_secret: String,
    code: String,
    verifier: String,
    redirect: String,
) -> Result<String> {
    tokio::task::spawn_blocking(move || -> Result<String> {
        let mut response = http_agent()
            .post(&endpoints_token_url)
            .header("Accept", "application/json")
            .send_form([
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", redirect.as_str()),
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
                ("code_verifier", verifier.as_str()),
            ])
            .map_err(|e| Error::string(&format!("token request failed: {e}")))?;
        read_json(&mut response)?
            .get("id_token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| Error::string("the token answer has no id_token"))
    })
    .await
    .map_err(|e| Error::string(&format!("token task failed: {e}")))?
}

struct JwksCache {
    url: String,
    fetched: Instant,
    keys: Vec<Jwk>,
}

static JWKS: Mutex<Option<JwksCache>> = Mutex::new(None);

/// The provider's keys, cached for an hour. `force` asks for a new copy, unless one was fetched
/// in the last few seconds.
async fn provider_keys(url: &str, force: bool) -> Result<Vec<Jwk>> {
    {
        let cache = JWKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = cache.as_ref().filter(|cached| cached.url == url) {
            let age = cached.fetched.elapsed();
            if (!force && age < JWKS_TTL) || (force && age < JWKS_MIN_REFRESH) {
                return Ok(cached.keys.clone());
            }
        }
    }
    let address = url.to_string();
    let keys = tokio::task::spawn_blocking(move || -> Result<Vec<Jwk>> {
        let mut response = http_agent()
            .get(&address)
            .call()
            .map_err(|e| Error::string(&format!("key request failed: {e}")))?;
        Ok(oidc::parse_jwks(&read_json(&mut response)?))
    })
    .await
    .map_err(|e| Error::string(&format!("key task failed: {e}")))??;
    *JWKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(JwksCache {
        url: url.to_string(),
        fetched: Instant::now(),
        keys: keys.clone(),
    });
    Ok(keys)
}

/// The sign-in could not be completed. `code` is what the theme sees in the address.
struct Failure {
    code: &'static str,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        // The reason goes to the log (never the provider's answer or any secret).
        tracing::warn!("sign-in with the provider failed: {error}");
        Self { code: FAILED }
    }
}

impl From<IdTokenError> for Failure {
    fn from(error: IdTokenError) -> Self {
        tracing::warn!("sign-in with the provider refused: {error}");
        Self { code: error.public_code() }
    }
}

impl From<sea_orm::DbErr> for Failure {
    fn from(error: sea_orm::DbErr) -> Self {
        Error::from(error).into()
    }
}

async fn verified_identity(
    ctx: &AppContext,
    provider: &str,
    pending: &PendingState,
    code: String,
) -> std::result::Result<Identity, Failure> {
    let (client_id, secret) = credentials(ctx, provider).await?;
    let ep = endpoints(ctx);
    let id_token = fetch_id_token(
        ep.token_url.clone(),
        client_id.clone(),
        secret,
        code,
        pending.code_verifier.clone(),
        redirect_uri(ctx, provider),
    )
    .await?;
    let check = |keys: &[Jwk]| {
        oidc::verify_id_token(
            &id_token,
            keys,
            &Expect {
                issuers: &ep.issuers,
                client_id: &client_id,
                nonce: &pending.nonce,
                now: Utc::now().timestamp(),
            },
        )
    };
    match check(&provider_keys(&ep.jwks_url, false).await?) {
        Err(IdTokenError::UnknownKey) => Ok(check(&provider_keys(&ep.jwks_url, true).await?)?),
        other => Ok(other?),
    }
}

/// Finds or creates the customer of a verified identity. The rules are in [`oidc::resolve`].
async fn customer_for(
    ctx: &AppContext,
    provider: &str,
    identity: &Identity,
    ip: Option<String>,
) -> std::result::Result<users::Model, Failure> {
    let linked = identities::Entity::find()
        .filter(identities::Column::Provider.eq(provider))
        .filter(identities::Column::Subject.eq(identity.subject.as_str()))
        .one(&ctx.db)
        .await?;
    let by_email = users::find_by_email(&ctx.db, &identity.email).await?;
    let refuse = || Failure { code: FAILED };

    let resolution = oidc::resolve(linked.as_ref().map(|i| i.customer_id), by_email.as_ref().map(|u| u.id), true)?;
    let (user, how) = match resolution {
        Resolution::Identity(id) => {
            let user = users::Entity::find_by_id(id).one(&ctx.db).await?.ok_or_else(refuse)?;
            (user, "signed_in")
        }
        Resolution::LinkToEmail(_) => (by_email.ok_or_else(refuse)?, "linked"),
        Resolution::CreateCustomer => {
            let name = identity
                .name
                .clone()
                .unwrap_or_else(|| identity.email.split('@').next().unwrap_or("Cliente").to_string());
            let created = auth::create_user_with_role(
                ctx,
                name,
                identity.email.clone(),
                auth::random_password(),
                "customer",
            )
            .await?;
            (created, "created")
        }
    };
    // Same answer as the other sign-ins when the account is blocked, or belongs to the team.
    if !user.is_active || user.role != "customer" {
        return Err(refuse());
    }
    let credentials_reset = how == "linked" && oidc::must_reset_credentials(email_proven(&ctx.db, user.id).await?);
    if credentials_reset {
        // Linking and closing the old way in are one step: both happen or neither does.
        let txn = ctx.db.begin().await?;
        close_unproven_account(&txn, &user).await?;
        insert_identity(&txn, &user, provider, identity).await?;
        mark_email_verified(&txn, user.id).await?;
        txn.commit().await?;
    } else if how != "signed_in" {
        insert_identity(&ctx.db, &user, provider, identity).await?;
        mark_email_verified(&ctx.db, user.id).await?;
    }
    audit::record(
        &ctx.db,
        &AuditActor::customer(&user, ip),
        "auth.customer_social_login",
        "user",
        user.id.to_string(),
        json!({ "provider": provider, "result": how, "credentials_reset": credentials_reset }),
    )
    .await?;
    Ok(user)
}

async fn insert_identity(
    db: &impl ConnectionTrait,
    user: &users::Model,
    provider: &str,
    identity: &Identity,
) -> std::result::Result<(), sea_orm::DbErr> {
    identities::ActiveModel {
        id: Set(Uuid::new_v4()),
        customer_id: Set(user.id),
        provider: Set(provider.to_string()),
        subject: Set(identity.subject.clone()),
        email: Set(identity.email.clone()),
        created_at: Set(Utc::now().fixed_offset()),
    }
    .insert(db)
    .await?;
    Ok(())
}

async fn email_proven(db: &impl ConnectionTrait, customer_id: Uuid) -> std::result::Result<bool, sea_orm::DbErr> {
    Ok(db
        .query_one_raw(statement(
            "SELECT 1 AS one FROM customer_email_proofs WHERE customer_id = $1",
            vec![customer_id.into()],
        ))
        .await?
        .is_some())
}

/// Records that the customer owns the mailbox (code sign-in, password reset, Google sign-in).
pub async fn mark_email_verified(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
) -> std::result::Result<(), sea_orm::DbErr> {
    db.execute_raw(statement(
        "INSERT INTO customer_email_proofs (customer_id) VALUES ($1) ON CONFLICT DO NOTHING",
        vec![customer_id.into()],
    ))
    .await?;
    link_guest_orders(db, customer_id).await
}

/// Moves the orders bought without an account to the customer who owns that e-mail. Nothing moves
/// until the mailbox is proven: anyone can register with someone else's address.
pub async fn link_guest_orders(
    db: &impl ConnectionTrait,
    customer_id: Uuid,
) -> std::result::Result<(), sea_orm::DbErr> {
    db.execute_raw(statement(
        "UPDATE orders SET customer_id = u.id, updated_at = now() \
         FROM users u JOIN customer_email_proofs p ON p.customer_id = u.id \
         WHERE u.id = $1 AND u.role = 'customer' AND u.is_active \
           AND orders.customer_id IS NULL \
           AND lower(btrim(orders.customer_email)) = lower(u.email)",
        vec![customer_id.into()],
    ))
    .await?;
    crate::services::marketing::claim_guest_choices(db, customer_id).await
}

/// Whoever registered this address with a password never proved the mailbox, and may be someone
/// else. The password is replaced by one nobody knows (code and Google sign-in still work), every
/// session and token ends (`token_version`), and pending password resets are dropped.
async fn close_unproven_account(
    db: &impl ConnectionTrait,
    user: &users::Model,
) -> std::result::Result<(), Failure> {
    let unusable = loco_rs::hash::hash_password(&auth::random_password()).map_err(Error::from)?;
    db.execute_raw(statement(
        "UPDATE users SET password_hash = $1, token_version = token_version + 1, updated_at = now() WHERE id = $2",
        vec![unusable.into(), user.id.into()],
    ))
    .await?;
    db.execute_raw(statement("DELETE FROM password_resets WHERE user_id = $1", vec![user.id.into()]))
        .await?;
    // Their marketing choice was not the owner's either.
    db.execute_raw(statement("DELETE FROM marketing_opt_ins WHERE customer_id = $1", vec![user.id.into()]))
        .await?;
    Ok(())
}

async fn issue_login_code(ctx: &AppContext, customer_id: Uuid, binding_hash: Option<String>) -> Result<String> {
    purge_expired(ctx).await?;
    let code = oidc::random_token();
    let expires = (Utc::now() + ChronoDuration::seconds(LOGIN_CODE_SECONDS)).fixed_offset();
    ctx.db
        .execute_raw(statement(
            "INSERT INTO social_login_codes (code_hash, customer_id, expires_at, binding_hash) VALUES ($1, $2, $3, $4)",
            vec![oidc::hash_token(&code).into(), customer_id.into(), expires.into(), binding_hash.into()],
        ))
        .await?;
    Ok(code)
}

/// Ends the sign-in at the provider's redirect. Returns where to send the browser: the theme's
/// address with `login_code`, or with `social_login_error` when it did not work. An unknown or
/// expired state has nowhere safe to go back to, so that one is an error answer.
pub async fn callback(
    ctx: &AppContext,
    provider: &str,
    params: CallbackParams,
    ip: Option<String>,
) -> Result<String> {
    check_provider(provider)?;
    let pending = match params.state.as_deref().filter(|s| !s.is_empty() && s.len() <= 200) {
        Some(state) => take_state(ctx, provider, state).await?,
        None => None,
    }
    .ok_or_else(|| Error::BadRequest("the sign-in expired or is not valid, start again".to_string()))?;
    let back = |key: &str, value: &str| oidc::with_query(&pending.return_to, key, value);

    if params.error.is_some() {
        return Ok(back("social_login_error", "denied"));
    }
    let Some(code) = params.code.filter(|c| !c.is_empty() && c.len() <= 2000) else {
        return Ok(back("social_login_error", FAILED));
    };
    let outcome = async {
        let identity = verified_identity(ctx, provider, &pending, code).await?;
        let user = customer_for(ctx, provider, &identity, ip).await?;
        Ok::<_, Failure>(issue_login_code(ctx, user.id, pending.binding_hash.clone()).await?)
    }
    .await;
    Ok(match outcome {
        Ok(login_code) => back("login_code", &login_code),
        Err(failure) => back("social_login_error", failure.code),
    })
}

// --- exchange -------------------------------------------------------------------------------

#[derive(Clone, Deserialize, schemars::JsonSchema)]
pub struct ExchangeInput {
    pub login_code: String,
    /// The value the theme sent to `start`. Without the right one the code is useless.
    #[serde(default)]
    pub binding: Option<String>,
}

/// Trades a `login_code` for the customer's session, once.
pub async fn exchange(ctx: &AppContext, input: ExchangeInput, ip: Option<String>) -> Result<AuthResponse> {
    let expired = || Error::BadRequest("the login code expired, sign in again".to_string());
    let code = input.login_code.trim();
    if code.is_empty() || code.len() > 200 {
        return Err(expired());
    }
    let row = ctx
        .db
        .query_one_raw(statement(
            "DELETE FROM social_login_codes WHERE code_hash = $1 AND expires_at > now() RETURNING customer_id, binding_hash",
            vec![oidc::hash_token(code).into()],
        ))
        .await?
        .ok_or_else(expired)?;
    // The code is already consumed: a wrong or missing binding cannot be retried.
    let stored: Option<String> = row.try_get("", "binding_hash")?;
    if !oidc::binding_matches(stored.as_deref(), input.binding.as_deref()) {
        return Err(expired());
    }
    let customer_id: Uuid = row.try_get("", "customer_id")?;
    let user = users::Entity::find_by_id(customer_id).one(&ctx.db).await?.ok_or_else(expired)?;
    if !user.is_active || user.role != "customer" {
        return Err(expired());
    }
    audit::record(
        &ctx.db,
        &AuditActor::customer(&user, ip),
        "auth.customer_social_exchange",
        "user",
        user.id.to_string(),
        json!({}),
    )
    .await?;
    auth::customer_session(ctx, user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_addresses_are_fixed_in_production_even_with_the_override_set() {
        let ep = endpoints_for(true, Some("http://127.0.0.1:9999"));
        assert_eq!(ep.auth_url, GOOGLE_AUTH_URL);
        assert_eq!(ep.token_url, GOOGLE_TOKEN_URL);
        assert_eq!(ep.jwks_url, GOOGLE_JWKS_URL);
        assert!(ep.issuers.contains(&"https://accounts.google.com".to_string()));
    }

    #[test]
    fn the_override_works_only_outside_production() {
        let ep = endpoints_for(false, Some("http://127.0.0.1:9999/"));
        assert_eq!(ep.auth_url, "http://127.0.0.1:9999/authorize");
        assert_eq!(ep.issuers, vec!["http://127.0.0.1:9999".to_string()]);
        assert_eq!(endpoints_for(false, None).auth_url, GOOGLE_AUTH_URL);
        assert_eq!(endpoints_for(false, Some("  ")).auth_url, GOOGLE_AUTH_URL);
    }

    #[test]
    fn only_a_complete_enabled_provider_is_ready() {
        let row = |enabled, id: Option<&str>, secret: Option<&str>| social_logins::Model {
            provider: GOOGLE.to_string(),
            enabled,
            client_id: id.map(str::to_string),
            client_secret_encrypted: secret.map(str::to_string),
            updated_at: Utc::now().fixed_offset(),
        };
        assert!(is_ready(&row(true, Some("id"), Some("x"))));
        assert!(!is_ready(&row(false, Some("id"), Some("x"))));
        assert!(!is_ready(&row(true, None, Some("x"))));
        assert!(!is_ready(&row(true, Some("id"), None)));
        assert!(!is_ready(&row(true, Some(""), Some("x"))));
    }
}
