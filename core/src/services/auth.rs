use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header::AUTHORIZATION, request::Parts, StatusCode},
};
use chrono::Utc;
use loco_rs::{auth::jwt::JWT, controller::ErrorDetail, hash, prelude::*};
use sea_orm::{Set, TransactionTrait};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::{
    models::users::{self, PublicUser},
    services::{
        account,
        audit::{self, AuditActor},
        events::{self, DomainEventInput},
        marketing,
        rate_limit,
    },
};

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct RegisterInput {
    pub name: String,
    pub email: String,
    pub password: String,
    pub document: Option<String>,
    pub phone: Option<String>,
    /// The customer ticked "I want to receive offers". Off when absent.
    #[serde(default)]
    pub marketing_opt_in: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct LoginInput {
    pub email: String,
    pub password: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub token_type: String,
    pub expires_in: u64,
    pub user: PublicUser,
}

/// Claim carried only by tokens issued by the Admin sign-in, after its second step.
const PANEL_CLAIM: &str = "panel";

fn sign_token(ctx: &AppContext, user: &users::Model, panel: bool) -> Result<(String, u64)> {
    let jwt_cfg = ctx.config.get_jwt_config()?;

    let mut extra_claims = Map::new();
    extra_claims.insert("role".to_string(), Value::String(user.role.clone()));
    extra_claims.insert("email".to_string(), Value::String(user.email.clone()));

    extra_claims.insert("ver".to_string(), Value::from(user.token_version));
    if panel {
        extra_claims.insert(PANEL_CLAIM.to_string(), Value::Bool(true));
    }

    let token = JWT::new(&jwt_cfg.secret)
        .generate_token(jwt_cfg.expiration, user.id.to_string(), extra_claims)
        .map_err(|e| Error::string(&format!("failed to generate jwt: {e}")))?;

    Ok((token, jwt_cfg.expiration))
}

/// Token do Storefront, assinado com a configuração `auth.jwt` do Loco.rs.
pub fn issue_token(ctx: &AppContext, user: &users::Model) -> Result<(String, u64)> {
    sign_token(ctx, user, false)
}

/// Token accepted by the Admin API.
pub fn issue_admin_token(ctx: &AppContext, user: &users::Model) -> Result<(String, u64)> {
    sign_token(ctx, user, true)
}

/// A password nobody knows, for accounts that sign in with a code.
pub fn random_password() -> String {
    super::admin_login::random_token()
}

/// The storefront session of a customer.
pub fn customer_session(ctx: &AppContext, user: users::Model) -> Result<AuthResponse> {
    let (token, expires_in) = issue_token(ctx, &user)?;
    Ok(AuthResponse {
        token,
        token_type: "Bearer".to_string(),
        expires_in,
        user: user.into(),
    })
}

pub fn validate_password(password: &str) -> Result<()> {
    if password.len() < 8 {
        return Err(Error::BadRequest(
            "password must have at least 8 characters".to_string(),
        ));
    }
    Ok(())
}

async fn create_user_inner(
    ctx: &AppContext,
    name: String,
    email: String,
    password: String,
    role: &str,
    document: Option<String>,
    phone: Option<String>,
) -> Result<users::Model> {
    let normalized_email = email.trim().to_lowercase();
    let trimmed_name = name.trim().to_string();

    if trimmed_name.is_empty() {
        return Err(Error::BadRequest("name is required".to_string()));
    }
    if !normalized_email.contains('@') {
        return Err(Error::BadRequest("invalid email address".to_string()));
    }
    validate_password(&password)?;

    if users::find_by_email(&ctx.db, &normalized_email)
        .await?
        .is_some()
    {
        return Err(Error::BadRequest("email already registered".to_string()));
    }

    let password_hash = hash::hash_password(&password)?;
    let now = Utc::now().fixed_offset();

    let txn = ctx.db.begin().await?;
    let active_model = users::ActiveModel {
        id: Set(Uuid::new_v4()),
        email: Set(normalized_email),
        password_hash: Set(password_hash),
        name: Set(trimmed_name),
        document: Set(document),
        phone: Set(phone),
        external_id: Set(None),
        role: Set(role.to_string()),
        is_active: Set(true),
        token_version: Set(0),
        created_at: Set(now),
        updated_at: Set(now),
    };

    let created = active_model.insert(&txn).await?;

    if created.role == "customer" {
        events::publish(
            &txn,
            DomainEventInput::new(
                events::CUSTOMER_CREATED,
                "customer",
                created.id,
                json!({
                    "id": created.id,
                    "name": created.name,
                    "email": created.email,
                    "document": created.document,
                    "phone": created.phone,
                    "is_active": created.is_active,
                    "created_at": created.created_at.to_rfc3339(),
                }),
            ),
        )
        .await?;
    }

    txn.commit().await?;
    Ok(created)
}

/// Cria um usuário com qualquer role (`customer`, `operator`, `admin`).
pub async fn create_user_with_role(
    ctx: &AppContext,
    name: String,
    email: String,
    password: String,
    role: &str,
) -> Result<users::Model> {
    create_user_inner(ctx, name, email, password, role, None, None).await
}

/// Registro público de cliente (`role = "customer"`).
pub async fn register_customer(ctx: &AppContext, input: RegisterInput) -> Result<AuthResponse> {
    if !super::customer_login::passwords_allowed(ctx).await? {
        return Err(Error::BadRequest(
            "sign in with the code sent to your e-mail".to_string(),
        ));
    }
    let document = account::normalize_document(input.document.as_deref())?;
    let phone = account::normalize_phone(input.phone.as_deref())?;
    let user = create_user_inner(
        ctx,
        input.name,
        input.email,
        input.password,
        "customer",
        document,
        phone,
    )
    .await?;
    if input.marketing_opt_in {
        marketing::record(&ctx.db, user.id, true, marketing::Origin::Signup, None).await?;
    }
    let (token, expires_in) = issue_token(ctx, &user)?;

    Ok(AuthResponse {
        token,
        token_type: "Bearer".to_string(),
        expires_in,
        user: user.into(),
    })
}

/// Checks e-mail and password, counting failures per e-mail.
pub async fn verify_credentials(ctx: &AppContext, input: &LoginInput) -> Result<users::Model> {
    let account_key = input.email.trim().to_lowercase();
    if rate_limit::is_blocked(rate_limit::FAILED_LOGIN, &account_key) {
        return Err(rate_limit::too_many_requests());
    }
    let wrong_credentials = || {
        rate_limit::record(rate_limit::FAILED_LOGIN, &account_key);
        Error::Unauthorized("invalid credentials".to_string())
    };

    let user = users::find_by_email(&ctx.db, &input.email)
        .await?
        .ok_or_else(wrong_credentials)?;

    if !user.is_active {
        return Err(Error::Unauthorized("account is inactive".to_string()));
    }

    if !hash::verify_password(&input.password, &user.password_hash) {
        return Err(wrong_credentials());
    }
    Ok(user)
}

/// Storefront sign-in. Its token is refused by the Admin API.
pub async fn login(ctx: &AppContext, input: LoginInput) -> Result<AuthResponse> {
    if !super::customer_login::passwords_allowed(ctx).await? {
        return Err(Error::BadRequest(
            "sign in with the code sent to your e-mail".to_string(),
        ));
    }
    let user = verify_credentials(ctx, &input).await?;
    let (token, expires_in) = issue_token(ctx, &user)?;

    Ok(AuthResponse {
        token,
        token_type: "Bearer".to_string(),
        expires_in,
        user: user.into(),
    })
}

/// Extrai e valida o Bearer token do header `Authorization` e carrega o usuário ativo.
async fn extract_authenticated_user(parts: &Parts, ctx: &AppContext) -> Result<users::Model> {
    Ok(extract_session(parts, ctx).await?.0)
}

/// Admin API: besides the role, the token must come from the Admin sign-in.
async fn extract_panel_user(parts: &Parts, ctx: &AppContext) -> Result<users::Model> {
    let (user, panel) = extract_session(parts, ctx).await?;
    if user.is_admin_panel_user() && !panel {
        return Err(Error::Unauthorized(
            "sign in to the Admin to use this".to_string(),
        ));
    }
    Ok(user)
}

async fn extract_session(parts: &Parts, ctx: &AppContext) -> Result<(users::Model, bool)> {
    let auth_header = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| Error::Unauthorized("missing Authorization header".to_string()))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .ok_or_else(|| Error::Unauthorized("expected Bearer token".to_string()))?;

    let jwt_cfg = ctx.config.get_jwt_config()?;
    let token_data = JWT::new(&jwt_cfg.secret)
        .validate(token)
        .map_err(|_| Error::Unauthorized("invalid or expired token".to_string()))?;

    let user_id = Uuid::parse_str(&token_data.claims.pid)
        .map_err(|_| Error::Unauthorized("invalid token subject".to_string()))?;

    let user = users::find_by_id(&ctx.db, user_id)
        .await?
        .ok_or_else(|| Error::Unauthorized("user not found".to_string()))?;

    if !user.is_active {
        return Err(Error::Unauthorized("account is inactive".to_string()));
    }

    // Tokens emitidos antes da claim `ver` equivalem à versão 0.
    let token_version = token_data
        .claims
        .claims
        .get("ver")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if token_version != i64::from(user.token_version) {
        return Err(Error::Unauthorized("invalid or expired token".to_string()));
    }

    let panel = token_data
        .claims
        .claims
        .get(PANEL_CLAIM)
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Ok((user, panel))
}

/// Axum Extractor para qualquer usuário autenticado (Storefront / Customers).
/// Equivalente ao middleware `auth:sanctum` + `$request->user()` no Laravel.
#[derive(Clone, Debug)]
pub struct AuthUser {
    pub user: users::Model,
    pub ip: Option<String>,
}

impl AuthUser {
    pub fn audit_actor(&self) -> AuditActor {
        AuditActor::customer(&self.user, self.ip.clone())
    }
}

impl<S> FromRequestParts<S> for AuthUser
where
    AppContext: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let ctx = AppContext::from_ref(state);
        let user = extract_authenticated_user(parts, &ctx).await?;
        let ip = audit::extract_ip(&parts.headers);
        Ok(Self { user, ip })
    }
}

/// Axum Extractor exclusivo para rotas do Painel Admin (`admin` ou `operator`).
#[derive(Clone, Debug)]
pub struct AuthAdmin {
    pub user: users::Model,
    pub ip: Option<String>,
}

impl AuthAdmin {
    pub fn audit_actor(&self) -> AuditActor {
        AuditActor::admin(&self.user, self.ip.clone())
    }
}

impl<S> FromRequestParts<S> for AuthAdmin
where
    AppContext: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let ctx = AppContext::from_ref(state);
        let user = extract_panel_user(parts, &ctx).await?;

        if !user.is_admin_panel_user() {
            return Err(Error::Unauthorized(
                "admin or operator role required".to_string(),
            ));
        }

        let ip = audit::extract_ip(&parts.headers);
        Ok(Self { user, ip })
    }
}

/// Axum Extractor restrito exclusivamente ao papel `admin` (nega `operator` e `customer` com 403).
#[derive(Clone, Debug)]
pub struct AuthAdminOnly {
    pub user: users::Model,
    pub ip: Option<String>,
}

impl AuthAdminOnly {
    pub fn audit_actor(&self) -> AuditActor {
        AuditActor::admin(&self.user, self.ip.clone())
    }
}

impl<S> FromRequestParts<S> for AuthAdminOnly
where
    AppContext: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let ctx = AppContext::from_ref(state);
        let user = extract_panel_user(parts, &ctx).await?;

        if user.role != "admin" {
            return Err(Error::CustomError(
                StatusCode::FORBIDDEN,
                ErrorDetail::new("forbidden", "admin role required"),
            ));
        }

        let ip = audit::extract_ip(&parts.headers);
        Ok(Self { user, ip })
    }
}

/// Axum Extractor restrito à role `admin` (rejeita `operator` e `customer` com HTTP 403).
#[derive(Clone, Debug)]
pub struct AuthStrictAdmin {
    pub user: users::Model,
}

impl<S> FromRequestParts<S> for AuthStrictAdmin
where
    AppContext: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let ctx = AppContext::from_ref(state);
        let user = extract_panel_user(parts, &ctx).await?;

        if user.role != "admin" {
            return Err(Error::CustomError(
                StatusCode::FORBIDDEN,
                ErrorDetail::new("forbidden", "admin role required"),
            ));
        }

        Ok(Self { user })
    }
}

/// Axum Extractor opcional: se não houver `Authorization`, retorna `None`;
/// se houver, valida o token normalmente. Útil para carrinho anônimo/logado.
#[derive(Clone, Debug)]
pub struct OptionalAuthUser(pub Option<users::Model>);

impl<S> FromRequestParts<S> for OptionalAuthUser
where
    AppContext: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        if !parts.headers.contains_key(AUTHORIZATION) {
            return Ok(Self(None));
        }
        let ctx = AppContext::from_ref(state);
        let user = extract_authenticated_user(parts, &ctx).await?;
        Ok(Self(Some(user)))
    }
}
