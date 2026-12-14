use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "store_settings")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub store_name: String,
    pub store_description: Option<String>,
    pub support_email: Option<String>,
    pub default_locale: String,
    pub default_currency: String,
    pub accepted_currencies: Json,
    pub country_code: String,
    pub timezone: String,
    pub weight_unit: String,
    pub dimension_unit: String,
    pub shipping_origin_zip: Option<String>,
    pub allow_ai_crawlers: bool,
    pub merchant_feed_enabled: bool,
    pub show_cookie_notice: bool,
    pub customer_messages_enabled: bool,
    pub reviews_enabled: bool,
    /// Checkout asks for the CPF or CNPJ even when the payment plugin does not.
    pub require_customer_document: bool,
    pub whatsapp_number: Option<String>,
    pub price_request_url: Option<String>,
    pub customer_login_mode: String,
    pub tracking_scripts: Json,
    pub brand_color: Option<String>,
    pub logo_url: Option<String>,
    pub alert_digest_enabled: bool,
    pub installment_rules: Json,
    pub min_installment_cents: i32,
    pub min_installments_order_cents: i32,
    pub alert_digest_sent_on: Option<Date>,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
