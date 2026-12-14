use std::collections::HashMap;

use async_trait::async_trait;
use axum::{
    body::Bytes,
    extract::{Path, Query, Request},
    http::{HeaderMap, Method, StatusCode, Uri},
    middleware::{from_fn, Next},
    response::IntoResponse,
    Router as AxumRouter,
};
use loco_rs::{app::Initializer, prelude::*};
use serde_json::json;

use crate::{
    plugins::{self, traits::WebhookAction},
    services::{after_sales, audit::AuditActor, checkout, integrations},
};

/// The query of an OAuth return, taken out of the address before the request is logged.
#[derive(Clone)]
struct CallbackQuery(String);

const WEBHOOK_PREFIX: &str = "/api/v1/webhooks/plugins/";

async fn hide_callback_query(mut request: Request, next: Next) -> axum::response::Response {
    let uri = request.uri();
    if request.method() == Method::GET && uri.path().starts_with(WEBHOOK_PREFIX) {
        if let (Some(query), Ok(bare)) = (uri.query(), uri.path().parse::<Uri>()) {
            let query = CallbackQuery(query.to_string());
            *request.uri_mut() = bare;
            request.extensions_mut().insert(query);
        }
    }
    next.run(request).await
}

/// The return carries an authorization code and the owner's `state`: neither belongs in the log.
pub struct OauthCallbackInitializer;

#[async_trait]
impl Initializer for OauthCallbackInitializer {
    fn name(&self) -> String {
        "oauth-callback-log".to_string()
    }

    // Added after the framework's middlewares, so it runs before its request logger.
    async fn after_routes(&self, router: AxumRouter, _ctx: &AppContext) -> Result<AxumRouter> {
        Ok(router.layer(from_fn(hide_callback_query)))
    }
}

pub(crate) async fn handle_oauth_callback(
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    request: Request,
) -> Result<Response> {
    let query = request
        .extensions()
        .get::<CallbackQuery>()
        .map(|q| q.0.clone())
        .unwrap_or_default();
    let query: HashMap<String, String> =
        url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let (status, reply) = integrations::handle_oauth_callback(&ctx, &slug, query).await?;
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    Ok((status, axum::Json(reply)).into_response())
}

pub(crate) async fn handle_plugin_webhook(
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    let mut header_map = HashMap::new();
    for (k, v) in &headers {
        if let Ok(val) = v.to_str() {
            header_map.insert(k.as_str().to_lowercase(), val.to_string());
        }
    }

    if integrations::find_active(&ctx, &slug).await?.is_some() {
        let (status, reply) =
            integrations::handle_webhook(&ctx, &slug, header_map, query, &body).await?;
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        return Ok((status, axum::Json(reply)).into_response());
    }

    let (provider, canonical_slug, provider_config) =
        plugins::manager::resolve_payment_provider(&ctx, &slug).await?;
    let result = provider
        .handle_webhook(header_map, body.to_vec(), provider_config)
        .await?;

    let plugin_actor = AuditActor::plugin(&canonical_slug);
    match result.action {
        WebhookAction::MarkPaid => {
            let order = checkout::confirm_payment_by_external_id(
                &ctx,
                &result.external_id,
                &plugin_actor,
            )
            .await?;
            format::json(json!({
                "processed": true,
                "action": "mark_paid",
                "order_id": order.id,
                "status": order.status
            }))
        }
        WebhookAction::MarkCanceled => {
            let order = checkout::cancel_order_by_external_id(
                &ctx,
                &result.external_id,
                &plugin_actor,
            )
            .await?;
            format::json(json!({
                "processed": true,
                "action": "mark_canceled",
                "order_id": order.id,
                "status": order.status
            }))
        }
        WebhookAction::Refunded | WebhookAction::ChargebackOpened => {
            let disputed = result.action == WebhookAction::ChargebackOpened;
            let refund = after_sales::record_gateway_refund(
                &ctx,
                &result.external_id,
                disputed,
                &plugin_actor,
            )
            .await?;
            format::json(json!({
                "processed": true,
                "action": if disputed { "chargeback_opened" } else { "refunded" },
                "refund_id": refund.map(|r| r.id)
            }))
        }
        WebhookAction::Ignore => format::json(json!({
            "processed": true,
            "action": "ignore"
        })),
    }
}
