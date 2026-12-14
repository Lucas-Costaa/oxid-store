use std::collections::BTreeMap;

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    models::store_settings,
    services::{
        audit::{self, AuditActor},
        installments::{self, InstallmentRule},
    },
};

const DEFAULT_ID: &str = "default";

const MAX_SCRIPTS: usize = 10;

/// Analytics or marketing script. The theme loads it only after consent for its category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TrackingScript {
    /// `analytics` or `marketing`.
    pub category: String,
    pub src: String,
    /// `data-*` attributes of the tag, such as `data-domain`.
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
}

fn validate_scripts(scripts: &[TrackingScript]) -> Result<()> {
    let bad = |message: &str| Err(Error::BadRequest(message.to_string()));
    if scripts.len() > MAX_SCRIPTS {
        return bad("at most 10 tracking scripts");
    }
    for script in scripts {
        if !matches!(script.category.as_str(), "analytics" | "marketing") {
            return bad("script category must be analytics or marketing");
        }
        let src = &script.src;
        if !src.starts_with("https://")
            || src.len() > 500
            || src.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'<>".contains(c))
        {
            return bad("script src must be an https:// address");
        }
        let valid_attributes = script.attributes.len() <= 10
            && script.attributes.iter().all(|(name, value)| {
                name.strip_prefix("data-").is_some_and(|rest| {
                    !rest.is_empty()
                        && rest
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                }) && value.len() <= 200
            });
        if !valid_attributes {
            return bad("script attributes must be data-* names with short values");
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct StoreSettingsDto {
    pub store_name: String,
    pub store_description: Option<String>,
    pub support_email: Option<String>,
    pub default_locale: String,
    pub default_currency: String,
    pub accepted_currencies: Vec<String>,
    pub country_code: String,
    pub timezone: String,
    pub weight_unit: String,
    pub dimension_unit: String,
    pub shipping_origin_zip: Option<String>,
    pub allow_ai_crawlers: bool,
    /// The built-in Google Merchant Center plugin: publishes `/feeds/products.xml`.
    pub merchant_feed_enabled: bool,
    pub show_cookie_notice: bool,
    /// Customers can send messages about their orders.
    pub customer_messages_enabled: bool,
    /// Customers who bought a product can review it; reviews show after the owner approves them.
    pub reviews_enabled: bool,
    /// Checkout always asks for the CPF or CNPJ (for invoices). Off: only when the payment plugin does.
    pub require_customer_document: bool,
    /// Digits with country code. Old setting, kept for themes that still read it: when
    /// `price_request_url` is empty they build a WhatsApp chat from it.
    pub whatsapp_number: Option<String>,
    /// Where "price on request" products send the customer: `https://`, `http://`, `mailto:` or
    /// `tel:`. May hold the placeholders `{product}`, `{url}` and `{slug}`.
    pub price_request_url: Option<String>,
    /// How customers sign in: `password` (default), `both` (password or e-mailed code) or `code`.
    pub customer_login_mode: String,
    pub tracking_scripts: Vec<TrackingScript>,
    /// `#rrggbb`, used in the header of the e-mails.
    pub brand_color: Option<String>,
    /// The logo shown in the e-mails: an `https://` address or a path on this store.
    pub logo_url: Option<String>,
    /// Send a daily e-mail summary to active admins when there are critical alerts.
    pub alert_digest_enabled: bool,
    /// Card installments: ranges with the fee charged to the customer. Empty: only one payment.
    pub installment_rules: Vec<InstallmentRule>,
    /// Smallest installment, in cents.
    pub min_installment_cents: i32,
    /// Smallest order total that can be paid in installments, in cents (0: no minimum).
    pub min_installments_order_cents: i32,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateStoreSettingsInput {
    pub store_name: Option<String>,
    pub store_description: Option<String>,
    pub support_email: Option<String>,
    pub default_locale: Option<String>,
    pub default_currency: Option<String>,
    pub accepted_currencies: Option<Vec<String>>,
    pub country_code: Option<String>,
    pub timezone: Option<String>,
    pub weight_unit: Option<String>,
    pub dimension_unit: Option<String>,
    pub shipping_origin_zip: Option<String>,
    pub allow_ai_crawlers: Option<bool>,
    pub merchant_feed_enabled: Option<bool>,
    pub show_cookie_notice: Option<bool>,
    pub customer_messages_enabled: Option<bool>,
    pub reviews_enabled: Option<bool>,
    pub require_customer_document: Option<bool>,
    pub whatsapp_number: Option<String>,
    pub price_request_url: Option<String>,
    pub customer_login_mode: Option<String>,
    pub tracking_scripts: Option<Vec<TrackingScript>>,
    pub brand_color: Option<String>,
    pub logo_url: Option<String>,
    pub alert_digest_enabled: Option<bool>,
    pub installment_rules: Option<Vec<InstallmentRule>>,
    pub min_installment_cents: Option<i32>,
    pub min_installments_order_cents: Option<i32>,
}

impl From<store_settings::Model> for StoreSettingsDto {
    fn from(m: store_settings::Model) -> Self {
        let accepted = serde_json::from_value::<Vec<String>>(m.accepted_currencies)
            .unwrap_or_else(|_| vec![m.default_currency.clone()]);
        Self {
            store_name: m.store_name,
            store_description: m.store_description,
            support_email: m.support_email,
            default_locale: m.default_locale,
            default_currency: m.default_currency,
            accepted_currencies: accepted,
            country_code: m.country_code,
            timezone: m.timezone,
            weight_unit: m.weight_unit,
            dimension_unit: m.dimension_unit,
            shipping_origin_zip: m.shipping_origin_zip,
            allow_ai_crawlers: m.allow_ai_crawlers,
            merchant_feed_enabled: m.merchant_feed_enabled,
            show_cookie_notice: m.show_cookie_notice,
            customer_messages_enabled: m.customer_messages_enabled,
            reviews_enabled: m.reviews_enabled,
            require_customer_document: m.require_customer_document,
            whatsapp_number: m.whatsapp_number,
            price_request_url: m.price_request_url,
            customer_login_mode: m.customer_login_mode,
            tracking_scripts: serde_json::from_value(m.tracking_scripts).unwrap_or_default(),
            brand_color: m.brand_color,
            logo_url: m.logo_url,
            alert_digest_enabled: m.alert_digest_enabled,
            installment_rules: serde_json::from_value(m.installment_rules).unwrap_or_default(),
            min_installment_cents: m.min_installment_cents,
            min_installments_order_cents: m.min_installments_order_cents,
            updated_at: m.updated_at,
        }
    }
}

async fn ensure_row(ctx: &AppContext) -> Result<store_settings::Model> {
    if let Some(existing) = store_settings::Entity::find_by_id(DEFAULT_ID.to_string())
        .one(&ctx.db)
        .await?
    {
        return Ok(existing);
    }

    let now = Utc::now().fixed_offset();
    let created = store_settings::ActiveModel {
        id: Set(DEFAULT_ID.to_string()),
        store_name: Set("OxidStore".to_string()),
        store_description: Set(None),
        support_email: Set(None),
        default_locale: Set("pt-BR".to_string()),
        default_currency: Set("BRL".to_string()),
        accepted_currencies: Set(json!(["BRL"])),
        country_code: Set("BR".to_string()),
        timezone: Set("America/Sao_Paulo".to_string()),
        weight_unit: Set("g".to_string()),
        dimension_unit: Set("cm".to_string()),
        shipping_origin_zip: Set(None),
        allow_ai_crawlers: Set(true),
        merchant_feed_enabled: Set(false),
        show_cookie_notice: Set(true),
        customer_messages_enabled: Set(true),
        reviews_enabled: Set(false),
        require_customer_document: Set(false),
        whatsapp_number: Set(None),
        price_request_url: Set(None),
        customer_login_mode: Set("both".to_string()),
        tracking_scripts: Set(json!([])),
        brand_color: Set(None),
        logo_url: Set(None),
        alert_digest_enabled: Set(true),
        alert_digest_sent_on: Set(None),
        installment_rules: Set(json!([])),
        min_installment_cents: Set(500),
        min_installments_order_cents: Set(0),
        updated_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;

    Ok(created)
}

pub async fn get_settings(ctx: &AppContext) -> Result<StoreSettingsDto> {
    let row = ensure_row(ctx).await?;
    Ok(row.into())
}

fn settings_snapshot(dto: &StoreSettingsDto) -> Value {
    json!({
        "store_name": dto.store_name,
        "store_description": dto.store_description,
        "support_email": dto.support_email,
        "default_locale": dto.default_locale,
        "default_currency": dto.default_currency,
        "accepted_currencies": dto.accepted_currencies,
        "country_code": dto.country_code,
        "timezone": dto.timezone,
        "weight_unit": dto.weight_unit,
        "dimension_unit": dto.dimension_unit,
        "shipping_origin_zip": dto.shipping_origin_zip,
        "allow_ai_crawlers": dto.allow_ai_crawlers,
        "merchant_feed_enabled": dto.merchant_feed_enabled,
        "show_cookie_notice": dto.show_cookie_notice,
        "customer_messages_enabled": dto.customer_messages_enabled,
        "reviews_enabled": dto.reviews_enabled,
        "require_customer_document": dto.require_customer_document,
        "whatsapp_number": dto.whatsapp_number,
        "price_request_url": dto.price_request_url,
        "customer_login_mode": dto.customer_login_mode,
        "tracking_scripts": dto.tracking_scripts,
        "brand_color": dto.brand_color,
        "logo_url": dto.logo_url,
        "alert_digest_enabled": dto.alert_digest_enabled,
        "installment_rules": dto.installment_rules,
        "min_installment_cents": dto.min_installment_cents,
        "min_installments_order_cents": dto.min_installments_order_cents,
    })
}

pub async fn update_settings(
    ctx: &AppContext,
    input: UpdateStoreSettingsInput,
    actor: &AuditActor,
) -> Result<StoreSettingsDto> {
    let existing = ensure_row(ctx).await?;
    let before_dto: StoreSettingsDto = existing.clone().into();
    let before_snap = settings_snapshot(&before_dto);
    let mut current_default_currency = existing.default_currency.clone();
    let mut current_accepted =
        serde_json::from_value::<Vec<String>>(existing.accepted_currencies.clone())
            .unwrap_or_else(|_| vec![current_default_currency.clone()]);

    let mut active: store_settings::ActiveModel = existing.into();

    if let Some(name) = input.store_name {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Err(Error::BadRequest("store_name cannot be empty".to_string()));
        }
        active.store_name = Set(trimmed);
    }

    if let Some(desc) = input.store_description {
        let trimmed = desc.trim().to_string();
        active.store_description = Set(if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        });
    }

    if let Some(email) = input.support_email {
        let trimmed = email.trim().to_string();
        active.support_email = Set(if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        });
    }

    if let Some(locale) = input.default_locale {
        let trimmed = locale.trim().to_string();
        if trimmed.is_empty() {
            return Err(Error::BadRequest(
                "default_locale cannot be empty".to_string(),
            ));
        }
        active.default_locale = Set(trimmed);
    }

    if let Some(currency) = input.default_currency {
        let code = currency.trim().to_ascii_uppercase();
        if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(Error::BadRequest(
                "default_currency must be a 3-letter ISO code (e.g. BRL, USD, EUR)".to_string(),
            ));
        }
        current_default_currency = code.clone();
        active.default_currency = Set(code);
    }

    if let Some(currencies) = input.accepted_currencies {
        let mut normalized: Vec<String> = Vec::new();
        for c in currencies {
            let code = c.trim().to_ascii_uppercase();
            if code.len() == 3
                && code.chars().all(|ch| ch.is_ascii_alphabetic())
                && !normalized.contains(&code)
            {
                normalized.push(code);
            }
        }
        current_accepted = normalized;
    }

    if !current_accepted.contains(&current_default_currency) {
        current_accepted.insert(0, current_default_currency);
    }
    active.accepted_currencies = Set(json!(current_accepted));

    if let Some(country) = input.country_code {
        let code = country.trim().to_ascii_uppercase();
        if code.len() != 2 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(Error::BadRequest(
                "country_code must be a 2-letter ISO code (e.g. BR, US, PT)".to_string(),
            ));
        }
        active.country_code = Set(code);
    }

    if let Some(tz) = input.timezone {
        let trimmed = tz.trim().to_string();
        if !trimmed.is_empty() {
            active.timezone = Set(trimmed);
        }
    }

    if let Some(wu) = input.weight_unit {
        let u = wu.trim().to_ascii_lowercase();
        if !matches!(u.as_str(), "g" | "kg" | "lb" | "oz") {
            return Err(Error::BadRequest(
                "weight_unit must be one of: g, kg, lb, oz".to_string(),
            ));
        }
        active.weight_unit = Set(u);
    }

    if let Some(du) = input.dimension_unit {
        let u = du.trim().to_ascii_lowercase();
        if !matches!(u.as_str(), "cm" | "mm" | "in") {
            return Err(Error::BadRequest(
                "dimension_unit must be one of: cm, mm, in".to_string(),
            ));
        }
        active.dimension_unit = Set(u);
    }

    if let Some(origin_zip) = input.shipping_origin_zip {
        let trimmed = origin_zip.trim().to_string();
        if trimmed.is_empty() {
            active.shipping_origin_zip = Set(None);
        } else {
            let valid = trimmed.len() <= 20
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ');
            if !valid {
                return Err(Error::BadRequest(
                    "invalid shipping_origin_zip".to_string(),
                ));
            }
            active.shipping_origin_zip = Set(Some(trimmed));
        }
    }

    if let Some(allow) = input.allow_ai_crawlers {
        active.allow_ai_crawlers = Set(allow);
    }

    if let Some(enabled) = input.merchant_feed_enabled {
        active.merchant_feed_enabled = Set(enabled);
    }

    if let Some(show) = input.show_cookie_notice {
        active.show_cookie_notice = Set(show);
    }

    if let Some(mode) = input.customer_login_mode {
        let mode = mode.trim().to_ascii_lowercase();
        if !matches!(mode.as_str(), "password" | "both" | "code") {
            return Err(Error::BadRequest(
                "customer_login_mode must be one of: password, both, code".to_string(),
            ));
        }
        // Without e-mail delivery nobody would receive a code. `both` is safe:
        // the storefront keeps the password form until e-mail is set up.
        if mode == "code" && !crate::services::mail::is_configured(ctx).await? {
            return Err(Error::BadRequest(
                "set up e-mail delivery before allowing sign-in by code only".to_string(),
            ));
        }
        active.customer_login_mode = Set(mode);
    }

    if let Some(number) = input.whatsapp_number {
        let digits: String = number.chars().filter(char::is_ascii_digit).collect();
        if !digits.is_empty() && !(10..=15).contains(&digits.len()) {
            return Err(Error::BadRequest(
                "whatsapp_number needs country and area code, e.g. 5511999999999".to_string(),
            ));
        }
        active.whatsapp_number = Set((!digits.is_empty()).then_some(digits));
    }

    if let Some(url) = input.price_request_url {
        active.price_request_url = Set(normalize_price_request_url(&url).map_err(Error::BadRequest)?);
    }

    if let Some(enabled) = input.customer_messages_enabled {
        active.customer_messages_enabled = Set(enabled);
    }

    if let Some(enabled) = input.reviews_enabled {
        active.reviews_enabled = Set(enabled);
    }

    if let Some(require) = input.require_customer_document {
        active.require_customer_document = Set(require);
    }

    if let Some(enabled) = input.alert_digest_enabled {
        active.alert_digest_enabled = Set(enabled);
    }

    if input.installment_rules.is_some()
        || input.min_installment_cents.is_some()
        || input.min_installments_order_cents.is_some()
    {
        let min_installment = input.min_installment_cents.unwrap_or(active.min_installment_cents.clone().unwrap());
        let min_order = input
            .min_installments_order_cents
            .unwrap_or(active.min_installments_order_cents.clone().unwrap());
        installments::validate_minimums(i64::from(min_installment), i64::from(min_order))?;
        active.min_installment_cents = Set(min_installment);
        active.min_installments_order_cents = Set(min_order);
        if let Some(rules) = input.installment_rules {
            active.installment_rules = Set(json!(installments::validate_rules(&rules)?));
        }
    }

    if let Some(scripts) = input.tracking_scripts {
        validate_scripts(&scripts)?;
        active.tracking_scripts = Set(json!(scripts));
    }

    if let Some(color) = input.brand_color {
        let color = color.trim().to_ascii_lowercase();
        if color.is_empty() {
            active.brand_color = Set(None);
        } else {
            let valid = color.len() == 7
                && color.starts_with('#')
                && color[1..].chars().all(|c| c.is_ascii_hexdigit());
            if !valid {
                return Err(Error::BadRequest("brand_color must look like #1a2b3c".to_string()));
            }
            active.brand_color = Set(Some(color));
        }
    }

    if let Some(logo) = input.logo_url {
        let logo = logo.trim().to_string();
        if logo.is_empty() {
            active.logo_url = Set(None);
        } else {
            let valid = logo.len() <= 500
                && (logo.starts_with("https://") || logo.starts_with("http://") || logo.starts_with('/'))
                && !logo.starts_with("//")
                && !logo.chars().any(|c| c.is_whitespace() || c == '"' || c == '<' || c == '>');
            if !valid {
                return Err(Error::BadRequest(
                    "logo_url must be an http(s) address or a path on this store".to_string(),
                ));
            }
            active.logo_url = Set(Some(logo));
        }
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;
    let dto: StoreSettingsDto = updated.into();

    let diff = audit::diff_objects(&before_snap, &settings_snapshot(&dto));
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        audit::record(
            &ctx.db,
            actor,
            "settings.update",
            "settings",
            DEFAULT_ID,
            diff,
        )
        .await?;
    }

    Ok(dto)
}

/// Checks the "price on request" link. `Ok(None)` clears it. Only `https://`, `http://`,
/// `mailto:` and `tel:` are accepted, so a stored link can never run script in the storefront.
fn normalize_price_request_url(raw: &str) -> std::result::Result<Option<String>, String> {
    let url = raw.trim();
    if url.is_empty() {
        return Ok(None);
    }
    if url.chars().count() > 500 {
        return Err("price_request_url must have at most 500 characters".to_string());
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '<' || c == '>') {
        return Err("price_request_url cannot have spaces or the characters \" < >".to_string());
    }
    let lower = url.to_ascii_lowercase();
    let (rest, web) = if let Some(r) = lower.strip_prefix("https://") {
        (r, true)
    } else if let Some(r) = lower.strip_prefix("http://") {
        (r, true)
    } else if let Some(r) = lower.strip_prefix("mailto:") {
        (r, false)
    } else if let Some(r) = lower.strip_prefix("tel:") {
        (r, false)
    } else {
        return Err("price_request_url must start with https://, http://, mailto: or tel:".to_string());
    };
    if rest.is_empty() || (web && rest.starts_with('/')) {
        return Err("price_request_url is incomplete".to_string());
    }
    Ok(Some(url.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_request_url_accepts_the_allowed_schemes() {
        for ok in [
            "https://wa.me/5511999999999",
            "http://example.com/contact?p={product}",
            "HTTPS://Example.com/chat",
            "mailto:loja@exemplo.com.br",
            "tel:+5511999999999",
            "https://chat.example.com/?q={product}&u={url}&s={slug}",
        ] {
            assert_eq!(normalize_price_request_url(ok), Ok(Some(ok.to_string())), "{ok}");
        }
        assert_eq!(
            normalize_price_request_url("  https://wa.me/55  "),
            Ok(Some("https://wa.me/55".to_string()))
        );
    }

    #[test]
    fn price_request_url_empty_clears() {
        assert_eq!(normalize_price_request_url(""), Ok(None));
        assert_eq!(normalize_price_request_url("   "), Ok(None));
    }

    #[test]
    fn price_request_url_rejects_other_schemes_and_junk() {
        for bad in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<b>x</b>",
            "ftp://example.com",
            "file:///etc/passwd",
            "//example.com/x",
            "/relative/path",
            "wa.me/5511999999999",
            "5511999999999",
            "https://",
            "mailto:",
            "https://exa mple.com",
            "https://example.com/\"onclick=x",
        ] {
            assert!(normalize_price_request_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn price_request_url_has_a_length_limit() {
        let long = format!("https://example.com/{}", "a".repeat(481));
        assert_eq!(long.chars().count(), 501);
        assert!(normalize_price_request_url(&long).is_err());
        let max = format!("https://example.com/{}", "a".repeat(480));
        assert_eq!(max.chars().count(), 500);
        assert!(normalize_price_request_url(&max).is_ok());
    }

    fn script(category: &str, src: &str, attribute: &str) -> TrackingScript {
        TrackingScript {
            category: category.into(),
            src: src.into(),
            attributes: BTreeMap::from([(attribute.into(), "x".into())]),
        }
    }

    #[test]
    fn tracking_scripts_are_https_with_data_attributes() {
        let ok = script("analytics", "https://stats.example/a.js", "data-domain");
        assert!(validate_scripts(&[ok]).is_ok());
        for bad in [
            script("necessary", "https://s.example/a.js", "data-a"),
            script("analytics", "http://s.example/a.js", "data-a"),
            script("analytics", "javascript:alert(1)", "data-a"),
            script("marketing", "https://s.example/a.js", "onload"),
        ] {
            assert!(validate_scripts(&[bad.clone()]).is_err(), "{bad:?}");
        }
    }
}
