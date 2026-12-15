pub use sea_orm_migration::prelude::*;

mod m20250101_000001_users;
mod m20250101_000002_products;
mod m20250101_000003_product_variants;
mod m20250102_000004_product_images;
mod m20250102_000005_carts;
mod m20250102_000006_cart_items;
mod m20250103_000007_orders;
mod m20250103_000008_order_items;
mod m20250104_000009_plugins;
mod m20250105_000010_media_assets;
mod m20250106_000011_collections;
mod m20250106_000012_collection_products;
mod m20250106_000013_enrich_catalog;
mod m20250107_000014_discounts;
mod m20250108_000015_api_tokens;
mod m20250108_000016_variant_image;
mod m20250109_000017_store_settings;
mod m20250110_000018_plugin_versions;
mod m20250111_000019_customer_accounts;
mod m20250112_000020_order_messages;
mod m20250113_000021_message_needs_reply;
mod m20250114_000022_audit_logs;
mod m20250114_000023_shipping_origin;
mod m20250115_000030_events_webhooks;
mod m20250116_000040_catalog_standard_fields;
mod m20250117_000050_email_security;
mod m20250118_000060_seo;
mod m20250119_000070_privacy;
mod m20250120_000080_after_sales;
mod m20250121_000090_catalog_imports;
mod m20250122_000100_customer_messages;
mod m20250123_000110_plugin_data;
mod m20250124_000120_plugin_data_version;
mod m20250125_000130_digital_products;
mod m20250126_000140_download_grants;
mod m20250127_000150_subscriptions;
mod m20250128_000160_email_templates;
mod m20250129_000170_email_switches;
mod m20250130_000180_email_outbox_template;
mod m20250131_000190_order_payer;
mod m20250201_000200_merchant_feed;
mod m20250202_000210_saved_card;
mod m20250203_000220_alert_dismissals;
mod m20250204_000230_subscription_only;
mod m20250208_000270_price_on_request;
mod m20250209_000280_customer_login_code;
mod m20250210_000290_customer_login_default_both;
mod m20250211_000300_coupon_scope;
mod m20250212_000310_card_installments;
mod m20250213_000320_price_request_url;
mod m20250214_000330_coupon_buyer_limits;
mod m20250215_000340_social_login;
mod m20250216_000350_social_login_binding;
mod m20250205_000240_license_keys;
mod m20250206_000250_alert_digest;
mod m20250207_000260_product_tags;
mod m20250217_000360_product_reviews;
mod m20250218_000370_guest_order_email;
mod m20250219_000380_marketing_opt_in;
mod m20250220_000390_plugin_outbound;
mod m20250222_000410_order_invoices;
mod m20250223_000420_collection_tree;
mod m20250224_000430_affiliate_products;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20250101_000001_users::Migration),
            Box::new(m20250101_000002_products::Migration),
            Box::new(m20250101_000003_product_variants::Migration),
            Box::new(m20250102_000004_product_images::Migration),
            Box::new(m20250102_000005_carts::Migration),
            Box::new(m20250102_000006_cart_items::Migration),
            Box::new(m20250103_000007_orders::Migration),
            Box::new(m20250103_000008_order_items::Migration),
            Box::new(m20250104_000009_plugins::Migration),
            Box::new(m20250105_000010_media_assets::Migration),
            Box::new(m20250106_000011_collections::Migration),
            Box::new(m20250106_000012_collection_products::Migration),
            Box::new(m20250106_000013_enrich_catalog::Migration),
            Box::new(m20250107_000014_discounts::Migration),
            Box::new(m20250108_000015_api_tokens::Migration),
            Box::new(m20250108_000016_variant_image::Migration),
            Box::new(m20250109_000017_store_settings::Migration),
            Box::new(m20250110_000018_plugin_versions::Migration),
            Box::new(m20250111_000019_customer_accounts::Migration),
            Box::new(m20250112_000020_order_messages::Migration),
            Box::new(m20250113_000021_message_needs_reply::Migration),
            Box::new(m20250114_000022_audit_logs::Migration),
            Box::new(m20250114_000023_shipping_origin::Migration),
            Box::new(m20250115_000030_events_webhooks::Migration),
            Box::new(m20250116_000040_catalog_standard_fields::Migration),
            Box::new(m20250117_000050_email_security::Migration),
            Box::new(m20250118_000060_seo::Migration),
            Box::new(m20250119_000070_privacy::Migration),
            Box::new(m20250120_000080_after_sales::Migration),
            Box::new(m20250121_000090_catalog_imports::Migration),
            Box::new(m20250122_000100_customer_messages::Migration),
            Box::new(m20250123_000110_plugin_data::Migration),
            Box::new(m20250124_000120_plugin_data_version::Migration),
            Box::new(m20250125_000130_digital_products::Migration),
            Box::new(m20250126_000140_download_grants::Migration),
            Box::new(m20250127_000150_subscriptions::Migration),
            Box::new(m20250128_000160_email_templates::Migration),
            Box::new(m20250129_000170_email_switches::Migration),
            Box::new(m20250130_000180_email_outbox_template::Migration),
            Box::new(m20250131_000190_order_payer::Migration),
            Box::new(m20250201_000200_merchant_feed::Migration),
            Box::new(m20250202_000210_saved_card::Migration),
            Box::new(m20250203_000220_alert_dismissals::Migration),
            Box::new(m20250204_000230_subscription_only::Migration),
            Box::new(m20250205_000240_license_keys::Migration),
            Box::new(m20250206_000250_alert_digest::Migration),
            Box::new(m20250207_000260_product_tags::Migration),
            Box::new(m20250208_000270_price_on_request::Migration),
            Box::new(m20250209_000280_customer_login_code::Migration),
            Box::new(m20250210_000290_customer_login_default_both::Migration),
            Box::new(m20250211_000300_coupon_scope::Migration),
            Box::new(m20250212_000310_card_installments::Migration),
            Box::new(m20250213_000320_price_request_url::Migration),
            Box::new(m20250214_000330_coupon_buyer_limits::Migration),
            Box::new(m20250215_000340_social_login::Migration),
            Box::new(m20250216_000350_social_login_binding::Migration),
            Box::new(m20250217_000360_product_reviews::Migration),
            Box::new(m20250218_000370_guest_order_email::Migration),
            Box::new(m20250219_000380_marketing_opt_in::Migration),
            Box::new(m20250220_000390_plugin_outbound::Migration),
            Box::new(m20250222_000410_order_invoices::Migration),
            Box::new(m20250223_000420_collection_tree::Migration),
            Box::new(m20250224_000430_affiliate_products::Migration),
        ]
    }
}
