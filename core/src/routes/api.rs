//! Every JSON endpoint under `/api`. Handlers live in `controllers/`.

use axum::{extract::DefaultBodyLimit, middleware::from_fn};
use loco_rs::{controller::AppRoutes, prelude::*};

use crate::controllers::upload;
use crate::services::{media_import, rate_limit};

pub fn register(routes: AppRoutes) -> AppRoutes {
    routes
        // Storefront: public and signed-in customer
        .add_route(storefront_status())
        .add_route(storefront_auth())
        .add_route(storefront_account())
        .add_route(storefront_privacy())
        .add_route(storefront_after_sales())
        .add_route(storefront_catalog())
        .add_route(storefront_carts())
        .add_route(storefront_checkout())
        .add_route(storefront_reviews())
        // Called by external services on behalf of plugins
        .add_route(plugin_webhooks())
        // Admin panel
        .add_route(admin_status())
        .add_route(admin_auth())
        .add_route(admin_team())
        .add_route(admin_ai())
        .add_route(admin_email())
        .add_route(admin_social_login())
        .add_route(admin_email_templates())
        .add_route(admin_audit_logs())
        .add_route(admin_products())
        .add_route(admin_collections())
        .add_route(admin_manufacturers())
        .add_route(admin_customers())
        .add_route(admin_pages())
        .add_route(admin_after_sales())
        .add_route(admin_imports())
        .add_route(admin_discounts())
        .add_route(admin_media())
        .add_route(admin_orders())
        .add_route(admin_subscriptions())
        .add_route(admin_plugins())
        .add_route(admin_storefront_theme())
        .add_route(admin_system())
        .add_route(admin_webhooks())
        .add_route(admin_reviews())
        .add_route(reference())
        // AI agents (MCP) and their tokens
        .add_route(mcp())
}

fn storefront_status() -> Routes {
    use crate::controllers::storefront as handlers;

    Routes::new()
        .prefix("/api/v1/storefront")
        .add("/status", get(handlers::status))
        .add("/settings", get(handlers::public_settings))
}

fn storefront_auth() -> Routes {
    use crate::controllers::storefront::auth as handlers;

    Routes::new()
        .prefix("/api/v1/storefront/auth")
        .add("/register", post(handlers::register).layer(from_fn(rate_limit::register)))
        .add("/login", post(handlers::login).layer(from_fn(rate_limit::login)))
        .add("/code/request", post(handlers::request_code).layer(from_fn(rate_limit::customer_code)))
        .add("/code/verify", post(handlers::verify_code).layer(from_fn(rate_limit::customer_code)))
        .add("/google/start", get(handlers::google_start).layer(from_fn(rate_limit::social_start)))
        .add("/google/callback", get(handlers::google_callback).layer(from_fn(rate_limit::social_callback)))
        .add("/exchange", post(handlers::social_exchange).layer(from_fn(rate_limit::social_exchange)))
        .add("/me", get(handlers::me))
        .add(
            "/password/forgot",
            post(handlers::forgot_password).layer(from_fn(rate_limit::reset)),
        )
        .add(
            "/password/reset",
            post(handlers::reset_password).layer(from_fn(rate_limit::reset)),
        )
}

fn storefront_account() -> Routes {
    use crate::controllers::storefront::account as handlers;

    Routes::new()
        .prefix("/api/v1/storefront/account")
        .add("/profile", patch(handlers::update_profile))
        .add("/marketing", get(handlers::marketing_opt_in))
        .add("/marketing", put(handlers::set_marketing_opt_in).layer(from_fn(rate_limit::consent)))
        .add("/password", post(handlers::change_password).layer(from_fn(rate_limit::password)))
        .add("/addresses", get(handlers::list_addresses))
        .add("/addresses", post(handlers::create_address))
        .add("/addresses/{id}", put(handlers::update_address))
        .add("/addresses/{id}", delete(handlers::delete_address))
        .add(
            "/addresses/{id}/default",
            post(handlers::set_default_address),
        )
}

fn storefront_privacy() -> Routes {
    use crate::controllers::storefront::privacy as handlers;

    Routes::new()
        .prefix("/api/v1/storefront")
        .add("/pages/{slug}", get(handlers::page))
        .add(
            "/privacy/consent",
            post(handlers::consent).layer(from_fn(rate_limit::consent)),
        )
        .add("/account/export", get(handlers::export))
        .add(
            "/account/delete",
            post(handlers::delete_account).layer(from_fn(rate_limit::password)),
        )
}

fn storefront_after_sales() -> Routes {
    use crate::controllers::storefront::after_sales as handlers;

    Routes::new()
        .prefix("/api/v1/storefront")
        .add("/orders/{id}/after-sales", get(handlers::overview))
        .add("/orders/{id}/returns", post(handlers::request_return))
        .add("/returns/{id}/cancel", post(handlers::cancel_return))
}

fn admin_imports() -> Routes {
    use crate::controllers::admin::imports as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/imports", get(handlers::list))
        .add("/imports/{id}", get(handlers::show))
        .add("/imports/{id}/apply", post(handlers::apply))
        .add("/imports/{id}/revert", post(handlers::revert))
        .add("/catalog-health", get(handlers::health))
}

fn admin_after_sales() -> Routes {
    use crate::controllers::admin::after_sales as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/orders/{id}/after-sales", get(handlers::overview))
        .add("/orders/{id}/shipments", post(handlers::create_shipment))
        .add("/shipments/{id}", patch(handlers::update_shipment))
        .add("/returns", get(handlers::list_returns))
        .add("/orders/{id}/returns", post(handlers::create_return))
        .add("/returns/{id}", patch(handlers::update_return))
        .add("/orders/{id}/refunds", post(handlers::create_refund))
        .add("/refunds/{id}", patch(handlers::update_refund))
        .add("/plugin-jobs/{slug}", get(handlers::plugin_jobs))
}

fn storefront_catalog() -> Routes {
    use crate::controllers::storefront::products as handlers;

    Routes::new()
        .prefix("/api/v1/storefront")
        .add("/collections", get(handlers::list_collections))
        .add("/manufacturers", get(handlers::list_manufacturers))
        .add("/products", get(handlers::list))
        .add("/products/{slug}", get(handlers::get_by_slug))
}

fn storefront_carts() -> Routes {
    use crate::controllers::storefront::carts as handlers;

    Routes::new()
        .prefix("/api/v1/storefront/carts")
        .add("/", post(handlers::create))
        .add("/{id}", get(handlers::get_one))
        .add("/{id}/items", post(handlers::add_item))
        .add("/{id}/items/{item_id}", patch(handlers::update_item))
        .add("/{id}/items/{item_id}", delete(handlers::remove_item))
        .add("/{id}/attach", post(handlers::attach))
        .add("/{id}/coupon", post(handlers::apply_coupon).layer(from_fn(rate_limit::coupon)))
        .add("/{id}/coupon", delete(handlers::remove_coupon))
}

fn storefront_checkout() -> Routes {
    use crate::controllers::storefront::{checkout as handlers, subscriptions as subscriptions_sf};

    Routes::new()
        .prefix("/api/v1/storefront")
        .add("/checkout", post(handlers::create_order))
        .add("/payment-methods", get(handlers::list_payment_methods))
        .add("/installments", get(handlers::quote_installments))
        .add("/orders/{id}/installments", get(handlers::order_installments))
        .add("/shipping/rates", post(handlers::calculate_shipping))
        .add("/address/{zip}", get(handlers::lookup_address))
        .add("/orders", get(handlers::list_my_orders))
        .add("/orders/{id}", get(handlers::get_my_order))
        .add("/orders/{id}/pay", post(handlers::pay_my_order))
        .add("/orders/{id}/cancel", post(handlers::cancel_my_order))
        .add("/orders/{id}/received", post(handlers::confirm_my_receipt))
        .add("/orders/{id}/messages", get(handlers::list_my_messages))
        .add("/orders/{id}/messages", post(handlers::post_my_message))
        .add("/orders/{id}/downloads", get(handlers::list_my_downloads))
        .add("/subscription-plans", get(subscriptions_sf::plans))
        .add("/subscriptions", get(subscriptions_sf::mine))
        .add("/subscriptions", post(subscriptions_sf::subscribe))
        .add("/subscriptions/{id}", post(subscriptions_sf::act))
        .add(
            "/downloads/{grant_id}",
            get(handlers::download_file).layer(from_fn(rate_limit::download)),
        )
}

fn plugin_webhooks() -> Routes {
    use crate::controllers::storefront::webhooks as handlers;

    Routes::new()
        .prefix("/api/v1/webhooks/plugins")
        .add("/{slug}", post(handlers::handle_plugin_webhook))
        .add(
            "/{slug}",
            get(handlers::handle_oauth_callback).layer(from_fn(rate_limit::social_callback)),
        )
}

fn admin_status() -> Routes {
    use crate::controllers::admin as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/status", get(handlers::status))
}

/// Rotas estritamente somente leitura para consulta de trilha de auditoria (papel `admin`).
fn admin_audit_logs() -> Routes {
    use crate::controllers::admin::audit_logs as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/audit-logs", get(handlers::list))
        .add(
            "/variants/{variant_id}/stock-history",
            get(handlers::variant_stock_history),
        )
}

fn admin_auth() -> Routes {
    use crate::controllers::admin::auth as handlers;

    Routes::new()
        .prefix("/api/v1/admin/auth")
        .add("/login", post(handlers::login).layer(from_fn(rate_limit::login)))
        .add("/me", get(handlers::me))
        .add(
            "/verify",
            post(handlers::verify).layer(from_fn(rate_limit::login)),
        )
        .add("/security", get(handlers::security))
        .add("/devices", get(handlers::list_devices))
        .add("/devices/{id}", delete(handlers::revoke_device))
}

fn admin_ai() -> Routes {
    use crate::controllers::admin::ai as handlers;

    Routes::new()
        .prefix("/api/v1/admin/ai")
        .add("/status", get(handlers::status))
        .add("/chat", post(handlers::chat))
}

fn admin_team() -> Routes {
    use crate::controllers::admin::team as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/team", get(handlers::list))
        .add("/team", post(handlers::create))
        .add("/team/{id}", patch(handlers::update))
        .add(
            "/auth/password",
            post(handlers::own_password).layer(from_fn(rate_limit::password)),
        )
}

fn admin_products() -> Routes {
    use crate::controllers::admin::products as handlers;

    Routes::new()
        .prefix("/api/v1/admin/products")
        .add("/", get(handlers::list))
        .add("/", post(handlers::create))
        .add("/{id}", get(handlers::get_one))
        .add("/{id}", put(handlers::update))
        .add("/{id}", delete(handlers::remove))
        .add("/{id}/preview-link", post(handlers::preview_link))
        .add("/{id}/variants", post(handlers::create_variant))
        .add("/{id}/variants/{variant_id}", put(handlers::update_variant))
        .add(
            "/{id}/variants/{variant_id}",
            delete(handlers::delete_variant),
        )
        .add("/{id}/files", get(handlers::list_files))
        .add(
            "/{id}/files",
            post(handlers::upload_file).layer(upload::body_limit(
                crate::services::product_files::max_bytes() as usize,
            )),
        )
        .add("/{id}/files/{file_id}", delete(handlers::delete_file))
        .add("/{id}/license-keys", get(handlers::license_keys_summary))
        .add("/{id}/license-keys", post(handlers::add_license_keys))
        .add(
            "/{id}/images",
            post(handlers::upload_image).layer(upload::body_limit(media_import::MAX_IMAGE_BYTES)),
        )
        .add("/{id}/images/attach", post(handlers::attach_image))
        .add("/{id}/images/reorder", put(handlers::reorder_images))
        .add("/{id}/images/{image_id}", delete(handlers::delete_image))
}

fn admin_collections() -> Routes {
    use crate::controllers::admin::collections as handlers;

    Routes::new()
        .prefix("/api/v1/admin/collections")
        .add("/", get(handlers::list))
        .add("/", post(handlers::create))
        .add("/{id}", put(handlers::update))
        .add("/{id}", delete(handlers::remove))
}

fn admin_manufacturers() -> Routes {
    use crate::controllers::admin::manufacturers as handlers;

    Routes::new()
        .prefix("/api/v1/admin/manufacturers")
        .add("/", get(handlers::list))
        .add("/", post(handlers::create))
        .add("/{id}", get(handlers::get_one))
        .add("/{id}", put(handlers::update))
        .add("/{id}", delete(handlers::remove))
}

fn admin_customers() -> Routes {
    use crate::controllers::admin::customers as handlers;

    Routes::new()
        .prefix("/api/v1/admin/customers")
        .add("/", get(handlers::list))
        .add("/{id}", get(handlers::get_one))
        .add("/{id}", patch(handlers::update))
        .add("/{id}/toggle", patch(handlers::toggle))
        .add("/{id}/panels", get(handlers::panels))
        .add("/{id}/export", get(crate::controllers::admin::privacy::export_customer))
        .add(
            "/{id}/anonymize",
            post(crate::controllers::admin::privacy::anonymize_customer),
        )
}

fn admin_pages() -> Routes {
    use crate::controllers::admin::privacy as handlers;

    Routes::new()
        .prefix("/api/v1/admin/pages")
        .add("/", get(handlers::pages))
        .add("/{slug}", put(handlers::save_page))
}

fn admin_discounts() -> Routes {
    use crate::controllers::admin::discounts as handlers;

    Routes::new()
        .prefix("/api/v1/admin/discounts")
        .add("/", get(handlers::list))
        .add("/", post(handlers::create))
        .add("/{id}/toggle", patch(handlers::toggle))
        .add("/{id}", put(handlers::update))
        .add("/{id}", delete(handlers::remove))
}

fn admin_media() -> Routes {
    use crate::controllers::admin::media as handlers;

    Routes::new()
        .prefix("/api/v1/admin/media")
        .add("/", get(handlers::list))
        .add(
            "/upload",
            post(handlers::upload).layer(upload::body_limit(media_import::MAX_IMAGE_BYTES)),
        )
        .add("/{id}", delete(handlers::remove))
}

fn admin_subscriptions() -> Routes {
    use crate::controllers::admin::subscriptions as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/subscription-plans", get(handlers::list_plans))
        .add("/subscription-plans", post(handlers::create_plan))
        .add("/subscription-plans/{id}", patch(handlers::update_plan))
        .add("/subscriptions", get(handlers::list))
        .add("/subscriptions/{id}", post(handlers::act))
}

fn admin_orders() -> Routes {
    use crate::controllers::admin::orders as handlers;

    Routes::new()
        .prefix("/api/v1/admin")
        .add("/dashboard", get(handlers::dashboard))
        .add("/dashboard/sales", get(handlers::sales_report))
        .add("/dashboard/health", get(handlers::store_health))
        .add("/dashboard/alerts/dismiss", post(handlers::dismiss_alert))
        .add("/orders", get(handlers::list))
        .add("/orders/counts", get(handlers::counts))
        .add("/orders/{id}", get(handlers::get_one))
        .add("/orders/{id}", patch(handlers::update))
        .add("/orders/{id}/invoice", put(handlers::record_invoice))
        .add("/orders/{id}/status", patch(handlers::update_status))
        .add("/orders/{id}/downloads", get(handlers::list_downloads))
        .add("/orders/{id}/downloads/send", post(handlers::resend_downloads))
        .add("/orders/{id}/downloads/{grant_id}/reset", post(handlers::reset_download))
        .add("/orders/{id}/downloads/{grant_id}/revoke", post(handlers::revoke_download))
        .add("/orders/{id}/downloads/{grant_id}/restore", post(handlers::restore_download))
        .add("/orders/{id}/messages", get(handlers::list_messages))
        .add("/orders/{id}/messages", post(handlers::post_message))
        .add(
            "/orders/{id}/messages/resolve",
            post(handlers::resolve_messages),
        )
        .add("/messages", get(handlers::list_conversations))
}

fn admin_plugins() -> Routes {
    use crate::controllers::admin::plugins as handlers;

    Routes::new()
        .prefix("/api/v1/admin/plugins")
        .add("/", get(handlers::list))
        .add(
            "/inspect",
            post(handlers::inspect).layer(upload::body_limit(handlers::MAX_PACKAGE_BYTES)),
        )
        .add(
            "/upload",
            post(handlers::upload).layer(upload::body_limit(handlers::MAX_PACKAGE_BYTES)),
        )
        .add("/{slug}/toggle", patch(handlers::toggle))
        .add("/{slug}/config", put(handlers::update_config))
        .add("/{slug}", get(handlers::detail))
        .add("/{slug}", delete(handlers::remove))
        .add("/{slug}/test", post(handlers::test))
        .add("/{slug}/versions", get(handlers::list_versions))
        .add("/{slug}/outbound", get(handlers::outbound_report))
        .add(
            "/{slug}/versions/{version}/activate",
            post(handlers::activate_version),
        )
}

fn reference() -> Routes {
    use crate::controllers::openapi as handlers;

    Routes::new().add("/api/openapi.json", get(handlers::show))
}

fn mcp() -> Routes {
    use crate::controllers::admin::mcp as handlers;

    Routes::new()
        .add(
            "/api/v1/mcp",
            post(handlers::mcp_endpoint).layer(DefaultBodyLimit::max(handlers::MCP_BODY_LIMIT)),
        )
        .add(
            "/api/v1/mcp/media",
            post(handlers::mcp_upload_media)
                .layer(upload::body_limit(media_import::MAX_IMAGE_BYTES)),
        )
        .add("/api/v1/admin/ai/tokens", get(handlers::list_tokens))
        .add("/api/v1/admin/ai/tokens", post(handlers::create_token))
        .add(
            "/api/v1/admin/ai/tokens/{id}",
            delete(handlers::revoke_token),
        )
}

fn admin_storefront_theme() -> Routes {
    use crate::controllers::admin::storefront_theme as handlers;

    Routes::new()
        .prefix("/api/v1/admin/storefront")
        .add("/theme", get(handlers::get_theme))
        .add(
            "/theme/upload",
            post(handlers::upload_theme).layer(upload::body_limit(handlers::MAX_ZIP_BYTES)),
        )
        .add("/theme", delete(handlers::reset_theme))
        .add("/theme/versions", get(handlers::list_versions))
        .add(
            "/theme/versions/{slug}/{version}/activate",
            post(handlers::activate_version),
        )
}

fn admin_system() -> Routes {
    use crate::controllers::admin::system as handlers;

    Routes::new()
        .add(
            "/api/v1/admin/system/update-check",
            get(handlers::check_update),
        )
        .add(
            "/api/v1/admin/system/update-trigger",
            post(handlers::trigger_update),
        )
        .add("/api/v1/admin/settings", get(handlers::get_store_settings))
        .add(
            "/api/v1/admin/settings",
            put(handlers::update_store_settings),
        )
}

fn admin_webhooks() -> Routes {
    use crate::controllers::admin::webhooks as handlers;

    Routes::new()
        .prefix("/api/v1/admin/webhooks")
        .add("/", get(handlers::list))
        .add("/", post(handlers::create))
        .add("/events", get(handlers::supported_events))
        .add("/deliveries", get(handlers::list_deliveries))
        .add(
            "/deliveries/{delivery_id}/redeliver",
            post(handlers::redeliver),
        )
        .add("/{id}", get(handlers::get_one))
        .add("/{id}", patch(handlers::update))
        .add("/{id}", delete(handlers::remove))
        .add("/{id}/rotate-secret", post(handlers::rotate_secret))
        .add("/{id}/test", post(handlers::send_test))
        .add(
            "/{id}/deliveries",
            get(handlers::list_subscription_deliveries),
        )
}

fn admin_email_templates() -> Routes {
    use crate::controllers::admin::email_templates as handlers;

    Routes::new()
        .prefix("/api/v1/admin/email-templates")
        .add("/", get(handlers::list))
        .add("/{key}", put(handlers::save))
        .add("/{key}", delete(handlers::reset))
        .add("/{key}/enabled", put(handlers::set_enabled))
        .add("/{key}/preview", post(handlers::preview))
        .add("/{key}/test", post(handlers::send_test))
}

fn admin_email() -> Routes {
    use crate::controllers::admin::email as handlers;

    Routes::new()
        .prefix("/api/v1/admin/email")
        .add("/settings", get(handlers::get_settings))
        .add("/settings", put(handlers::update_settings))
        .add("/test", post(handlers::send_test))
}

fn admin_social_login() -> Routes {
    use crate::controllers::admin::social_login as handlers;

    Routes::new()
        .prefix("/api/v1/admin/social-login")
        .add("/{provider}", get(handlers::get_settings))
        .add("/{provider}", put(handlers::update_settings))
}

fn storefront_reviews() -> Routes {
    use crate::controllers::storefront::reviews as handlers;

    Routes::new()
        .prefix("/api/v1/storefront")
        .add("/products/{slug}/reviews", get(handlers::list))
        .add(
            "/products/{slug}/reviews/eligibility",
            get(handlers::eligibility),
        )
        .add(
            "/products/{slug}/reviews",
            post(handlers::create).layer(from_fn(rate_limit::review_write)),
        )
        .add(
            "/reviews/{id}",
            patch(handlers::update).layer(from_fn(rate_limit::review_write)),
        )
        .add(
            "/reviews/{id}",
            delete(handlers::remove).layer(from_fn(rate_limit::review_write)),
        )
        .add(
            "/reviews/{id}/images",
            post(handlers::upload_image)
                .layer(upload::body_limit(crate::services::reviews::MAX_IMAGE_BYTES))
                .layer(from_fn(rate_limit::review_image)),
        )
        .add("/reviews/{id}/images/{image_id}", delete(handlers::remove_image))
}

fn admin_reviews() -> Routes {
    use crate::controllers::admin::reviews as handlers;

    Routes::new()
        .prefix("/api/v1/admin/reviews")
        .add("/", get(handlers::list))
        .add("/{id}", get(handlers::get_one))
        .add("/{id}/moderate", post(handlers::moderate))
        .add("/{id}/reply", post(handlers::reply))
        .add("/{id}", delete(handlers::remove))
}
