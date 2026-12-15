use std::collections::HashMap;

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    sea_query::{Expr, Func},
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::{
        cart_items, collection_products, collections, product_tags,
        manufacturers::{self as manufacturers_model, StorefrontManufacturer},
        media_assets, order_items, product_images, product_variants, products, subscription_plans,
        subscriptions,
    },
    services::{
        audit::{self, AuditActor, StockChangeEntry},
        events::{self, DomainEventInput},
        manufacturers, media,
    },
};

const ALLOWED_STATUSES: [&str; 3] = ["draft", "active", "archived"];

/// Deserializador para distinguir campo ausente (`None`) de campo explícito `null` (`Some(None)`).
pub fn deserialize_double_option<'de, T, D>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

pub fn normalize_external_id(raw: Option<&str>) -> Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if val.chars().count() > 120 {
        return Err(Error::BadRequest(
            "external_id must have at most 120 characters".to_string(),
        ));
    }
    Ok(Some(val.to_string()))
}

/// Valida e normaliza GTIN (EAN-8, UPC-A/GTIN-12, EAN-13/GTIN-13, GTIN-14) com dígito verificador GS1.
pub fn validate_gtin(raw: Option<&str>) -> Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let cleaned: String = val.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadRequest(
            "gtin must contain only digits".to_string(),
        ));
    }
    if !matches!(cleaned.len(), 8 | 12 | 13 | 14) {
        return Err(Error::BadRequest(
            "gtin must be 8, 12, 13, or 14 digits".to_string(),
        ));
    }
    let digits: Vec<u32> = cleaned.bytes().map(|b| u32::from(b - b'0')).collect();
    let (payload, last) = digits.split_at(digits.len() - 1);
    let check = last[0];
    let sum: u32 = payload
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| d * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    let expected = (10 - (sum % 10)) % 10;
    if check != expected {
        return Err(Error::BadRequest("invalid gtin check digit".to_string()));
    }
    Ok(Some(cleaned))
}

/// Valida e normaliza código NCM (exatamente 8 dígitos; aceita pontos/hífens/espaços na entrada).
pub fn validate_ncm(raw: Option<&str>) -> Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let cleaned: String = val
        .chars()
        .filter(|c| !matches!(c, '.' | '-' | ' '))
        .collect();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if cleaned.len() != 8 || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadRequest(
            "ncm must be exactly 8 digits".to_string(),
        ));
    }
    Ok(Some(cleaned))
}

/// Valida e normaliza código de origem da mercadoria (opcional, até 16 caracteres).
pub fn validate_origin_code(raw: Option<&str>) -> Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if val.chars().count() > 16 {
        return Err(Error::BadRequest(
            "origin_code must have at most 16 characters".to_string(),
        ));
    }
    Ok(Some(val.to_string()))
}

#[derive(Clone, Debug, Serialize)]
pub struct VariantDto {
    pub id: Uuid,
    pub product_id: Uuid,
    pub sku: String,
    pub title: String,
    pub price_cents: i64,
    pub compare_at_price_cents: Option<i64>,
    pub cost_cents: Option<i64>,
    pub gtin: Option<String>,
    pub external_id: Option<String>,
    pub stock_quantity: i32,
    pub reserved_quantity: i32,
    pub available_stock: i32,
    pub weight_grams: i32,
    pub length_cm: i32,
    pub width_cm: i32,
    pub height_cm: i32,
    pub image_url: Option<String>,
    pub attributes: Value,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

impl From<product_variants::Model> for VariantDto {
    fn from(v: product_variants::Model) -> Self {
        let available_stock = v.available_stock();
        Self {
            id: v.id,
            product_id: v.product_id,
            sku: v.sku,
            title: v.title,
            price_cents: v.price_cents,
            compare_at_price_cents: v.compare_at_price_cents,
            cost_cents: v.cost_cents,
            gtin: v.gtin,
            external_id: v.external_id,
            stock_quantity: v.stock_quantity,
            reserved_quantity: v.reserved_quantity,
            available_stock,
            weight_grams: v.weight_grams,
            length_cm: v.length_cm,
            width_cm: v.width_cm,
            height_cm: v.height_cm,
            image_url: v.image_url,
            attributes: v.attributes,
            created_at: v.created_at,
            updated_at: v.updated_at,
        }
    }
}

/// Projeção pública de variação para o Storefront (nunca expõe `cost_cents` nem `external_id`).
#[derive(Clone, Debug, Serialize)]
pub struct StorefrontVariantDto {
    pub id: Uuid,
    pub product_id: Uuid,
    pub sku: String,
    pub title: String,
    pub price_cents: i64,
    pub compare_at_price_cents: Option<i64>,
    pub gtin: Option<String>,
    pub stock_quantity: i32,
    pub reserved_quantity: i32,
    pub available_stock: i32,
    pub weight_grams: i32,
    pub length_cm: i32,
    pub width_cm: i32,
    pub height_cm: i32,
    pub image_url: Option<String>,
    pub attributes: Value,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

impl From<VariantDto> for StorefrontVariantDto {
    fn from(v: VariantDto) -> Self {
        Self {
            id: v.id,
            product_id: v.product_id,
            sku: v.sku,
            title: v.title,
            price_cents: v.price_cents,
            compare_at_price_cents: v.compare_at_price_cents,
            gtin: v.gtin,
            stock_quantity: v.stock_quantity,
            reserved_quantity: v.reserved_quantity,
            available_stock: v.available_stock,
            weight_grams: v.weight_grams,
            length_cm: v.length_cm,
            width_cm: v.width_cm,
            height_cm: v.height_cm,
            image_url: v.image_url,
            attributes: v.attributes,
            created_at: v.created_at,
            updated_at: v.updated_at,
        }
    }
}

/// A free label that crosses categories, such as a franchise or a theme.
#[derive(Clone, Debug, Serialize)]
pub struct ProductTag {
    pub name: String,
    pub slug: String,
}

const MAX_TAGS: usize = 20;
const MAX_TAG_CHARS: usize = 60;

/// Trims, drops empty ones and keeps one tag per slug.
fn normalize_tags(raw: Vec<String>) -> Result<Vec<ProductTag>> {
    let mut tags: Vec<ProductTag> = Vec::new();
    for value in raw {
        let name = value.trim().to_string();
        if name.chars().count() > MAX_TAG_CHARS {
            return Err(Error::BadRequest(format!(
                "a tag has at most {MAX_TAG_CHARS} characters"
            )));
        }
        let slug = slugify(&name);
        if slug.is_empty() || tags.iter().any(|t| t.slug == slug) {
            continue;
        }
        tags.push(ProductTag { name, slug });
    }
    if tags.len() > MAX_TAGS {
        return Err(Error::BadRequest(format!("a product has at most {MAX_TAGS} tags")));
    }
    Ok(tags)
}

async fn sync_product_tags<C: ConnectionTrait>(
    db: &C,
    product_id: Uuid,
    raw: Vec<String>,
) -> Result<()> {
    let tags = normalize_tags(raw)?;
    product_tags::Entity::delete_many()
        .filter(product_tags::Column::ProductId.eq(product_id))
        .exec(db)
        .await?;
    for tag in tags {
        product_tags::ActiveModel {
            product_id: Set(product_id),
            slug: Set(tag.slug),
            name: Set(tag.name),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct ProductDetail {
    pub id: Uuid,
    pub title: String,
    pub slug: String,
    pub description: Option<String>,
    pub brand: Option<String>,
    pub manufacturer_id: Option<Uuid>,
    pub manufacturer: Option<manufacturers_model::Model>,
    pub ncm: Option<String>,
    pub origin_code: Option<String>,
    pub external_id: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub status: String,
    pub product_type: String,
    pub affiliate_url: Option<String>,
    pub subscription_only: bool,
    pub price_on_request: bool,
    pub license_mode: String,
    pub metadata: Value,
    pub collection_ids: Vec<Uuid>,
    pub collections: Vec<collections::Model>,
    pub tags: Vec<ProductTag>,
    pub variants: Vec<VariantDto>,
    pub images: Vec<product_images::Model>,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

/// Projeção pública de produto para o Storefront (nunca expõe `external_id` nem `cost_cents`).
#[derive(Clone, Debug, Serialize)]
pub struct StorefrontProductDetail {
    pub id: Uuid,
    pub title: String,
    pub slug: String,
    pub description: Option<String>,
    pub brand: Option<String>,
    pub manufacturer_id: Option<Uuid>,
    pub manufacturer: Option<StorefrontManufacturer>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub status: String,
    pub product_type: String,
    pub affiliate_url: Option<String>,
    pub subscription_only: bool,
    pub price_on_request: bool,
    pub license_mode: String,
    pub metadata: Value,
    pub collection_ids: Vec<Uuid>,
    pub collections: Vec<collections::Model>,
    pub tags: Vec<ProductTag>,
    pub variants: Vec<StorefrontVariantDto>,
    pub images: Vec<product_images::Model>,
    /// Mean of the approved reviews (two decimals). Null with no reviews or with reviews off.
    pub avg_rating: Option<f64>,
    /// Approved reviews. Zero with reviews off.
    pub review_count: i64,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

impl From<ProductDetail> for StorefrontProductDetail {
    fn from(p: ProductDetail) -> Self {
        let affiliate = p.product_type == AFFILIATE_PRODUCT_TYPE;
        Self {
            id: p.id,
            title: p.title,
            slug: p.slug,
            description: p.description,
            brand: p.brand,
            manufacturer_id: p.manufacturer_id,
            manufacturer: p.manufacturer.map(Into::into),
            seo_title: p.seo_title,
            seo_description: p.seo_description,
            status: p.status,
            product_type: p.product_type,
            affiliate_url: p.affiliate_url,
            subscription_only: p.subscription_only,
            price_on_request: p.price_on_request,
            license_mode: p.license_mode,
            metadata: p.metadata,
            collection_ids: p.collection_ids,
            collections: p.collections,
            tags: p.tags,
            variants: p
                .variants
                .into_iter()
                .filter(|_| !affiliate)
                .map(|v| {
                    let mut dto = StorefrontVariantDto::from(v);
                    // The price of a product sold on request never leaves the server.
                    if p.price_on_request {
                        dto.price_cents = 0;
                        dto.compare_at_price_cents = None;
                    }
                    dto
                })
                .collect(),
            images: p.images,
            avg_rating: None,
            review_count: 0,
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PaginatedProducts {
    pub items: Vec<ProductDetail>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PaginatedStorefrontProducts {
    pub items: Vec<StorefrontProductDetail>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

impl From<PaginatedProducts> for PaginatedStorefrontProducts {
    fn from(p: PaginatedProducts) -> Self {
        Self {
            items: p.items.into_iter().map(Into::into).collect(),
            page: p.page,
            per_page: p.per_page,
            total: p.total,
        }
    }
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ListProductsFilter {
    pub status: Option<String>,
    pub search: Option<String>,
    pub collection: Option<String>,
    /// Tag slug, such as `mario-bros`.
    pub tag: Option<String>,
    pub manufacturer: Option<String>,
    pub page: Option<u64>,
    pub per_page: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateProductInput {
    pub title: String,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub brand: Option<String>,
    pub manufacturer_id: Option<Uuid>,
    pub ncm: Option<String>,
    pub origin_code: Option<String>,
    pub external_id: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub status: Option<String>,
    /// `physical` (default), `digital`, or `affiliate`.
    pub product_type: Option<String>,
    /// Required for an affiliate product. Absolute HTTP(S) marketplace link, including tracking parameters.
    pub affiliate_url: Option<String>,
    /// Digital products only: sold through subscription plans, not as a single purchase.
    pub subscription_only: Option<bool>,
    /// Hides the price and sends the customer to the store's price request link; the product cannot be bought online.
    pub price_on_request: Option<bool>,
    /// Digital products only: `none` (default), `generated`, or `list`.
    pub license_mode: Option<String>,
    pub metadata: Option<Value>,
    pub collection_ids: Option<Vec<Uuid>>,
    /// Tag names. The list replaces the current one.
    pub tags: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateProductInput {
    pub title: Option<String>,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub brand: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub manufacturer_id: Option<Option<Uuid>>,
    pub ncm: Option<String>,
    pub origin_code: Option<String>,
    pub external_id: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub status: Option<String>,
    /// `physical`, `digital`, or `affiliate`.
    pub product_type: Option<String>,
    /// Required when switching to affiliate. An omitted field keeps the existing link while the product is affiliate.
    pub affiliate_url: Option<String>,
    /// Digital products only: sold through subscription plans, not as a single purchase.
    pub subscription_only: Option<bool>,
    /// Hides the price and sends the customer to the store's price request link; the product cannot be bought online.
    pub price_on_request: Option<bool>,
    /// Digital products only: `none` (default), `generated`, or `list`.
    pub license_mode: Option<String>,
    pub metadata: Option<Value>,
    pub collection_ids: Option<Vec<Uuid>>,
    /// Tag names. The list replaces the current one.
    pub tags: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateVariantInput {
    pub sku: String,
    pub title: String,
    pub price_cents: i64,
    pub compare_at_price_cents: Option<i64>,
    pub cost_cents: Option<i64>,
    pub gtin: Option<String>,
    pub external_id: Option<String>,
    pub stock_quantity: Option<i32>,
    pub weight_grams: Option<i32>,
    pub length_cm: Option<i32>,
    pub width_cm: Option<i32>,
    pub height_cm: Option<i32>,
    pub image_url: Option<String>,
    pub attributes: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateVariantInput {
    pub sku: Option<String>,
    pub title: Option<String>,
    pub price_cents: Option<i64>,
    pub compare_at_price_cents: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub cost_cents: Option<Option<i64>>,
    pub gtin: Option<String>,
    pub external_id: Option<String>,
    pub stock_quantity: Option<i32>,
    pub weight_grams: Option<i32>,
    pub length_cm: Option<i32>,
    pub width_cm: Option<i32>,
    pub height_cm: Option<i32>,
    pub image_url: Option<String>,
    pub attributes: Option<Value>,
    /// Optional reason for the stock change (default `manual_adjustment`).
    pub stock_reason: Option<String>,
}

/// Plain letter for the accented Latin letters, so "Acessórios" becomes `acessorios`, not `acess-rios`.
fn fold_accent(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'ç' | 'Ç' => 'c',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        other => other,
    }
}

pub fn slugify(input: &str) -> String {
    slug_with(input, fold_accent)
}

/// The form written before accents were folded. Rows saved then still carry it, so lookups accept it.
pub fn legacy_slugify(input: &str) -> String {
    slug_with(input, |ch| ch)
}

fn slug_with(input: &str, fold: fn(char) -> char) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;

    for ch in input.trim().chars() {
        let lower = fold(ch).to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }

    slug.trim_matches('-').to_string()
}

pub const AFFILIATE_PRODUCT_TYPE: &str = "affiliate";
const MAX_AFFILIATE_URL_BYTES: usize = 2048;
pub const PRODUCT_TYPES: [&str; 3] = ["physical", "digital", AFFILIATE_PRODUCT_TYPE];

/// What the stores shows as available for a digital product: it has no stock to run out.
pub const UNLIMITED_STOCK: i32 = 999_999;

fn check_subscription_only(on: bool, product_type: &str) -> Result<()> {
    if on && product_type != "digital" {
        return Err(Error::BadRequest(
            "only a digital product can be sold by subscription only".to_string(),
        ));
    }
    Ok(())
}

fn validate_product_type(product_type: &str) -> Result<()> {
    if PRODUCT_TYPES.contains(&product_type) {
        Ok(())
    } else {
        Err(Error::BadRequest(format!(
            "invalid product_type '{product_type}'. Allowed: physical, digital, affiliate"
        )))
    }
}

fn validate_affiliate_url(value: Option<&str>) -> Result<String> {
    let value = value.map(str::trim).filter(|value| !value.is_empty()).ok_or_else(|| {
        Error::BadRequest("affiliate_url is required for an affiliate product".to_string())
    })?;
    if value.len() > MAX_AFFILIATE_URL_BYTES {
        return Err(Error::BadRequest(format!(
            "affiliate_url must be at most {MAX_AFFILIATE_URL_BYTES} bytes"
        )));
    }
    let valid = value.split_once("://").is_some_and(|(scheme, rest)| {
        (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
            && rest.split(['/', '?', '#']).next().is_some_and(|host| !host.is_empty() && !host.contains('@'))
    })
        && !value.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        && url::Url::parse(value).is_ok_and(|url| {
            url.has_host() && url.username().is_empty() && url.password().is_none()
        });
    if !valid {
        return Err(Error::BadRequest(
            "affiliate_url must be an absolute HTTP(S) link without credentials".to_string(),
        ));
    }
    Ok(value.to_string())
}

fn validate_status(status: &str) -> Result<()> {
    if ALLOWED_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(Error::BadRequest(format!(
            "invalid status '{status}'. Allowed: draft, active, archived"
        )))
    }
}

/// Enriquece uma lista de produtos carregando variações e imagens em lote (sem N+1).
async fn hydrate_products<C: ConnectionTrait>(
    db: &C,
    items: Vec<products::Model>,
) -> Result<Vec<ProductDetail>> {
    if items.is_empty() {
        return Ok(vec![]);
    }

    let product_ids: Vec<Uuid> = items.iter().map(|p| p.id).collect();

    let all_variants = product_variants::Entity::find()
        .filter(product_variants::Column::ProductId.is_in(product_ids.clone()))
        .order_by_asc(product_variants::Column::CreatedAt)
        .all(db)
        .await?;

    let all_images = product_images::Entity::find()
        .filter(product_images::Column::ProductId.is_in(product_ids.clone()))
        .order_by_asc(product_images::Column::Position)
        .order_by_asc(product_images::Column::CreatedAt)
        .all(db)
        .await?;

    let mut tags_by_product: HashMap<Uuid, Vec<ProductTag>> = HashMap::new();
    for t in product_tags::Entity::find()
        .filter(product_tags::Column::ProductId.is_in(product_ids.clone()))
        .order_by_asc(product_tags::Column::Name)
        .all(db)
        .await?
    {
        tags_by_product
            .entry(t.product_id)
            .or_default()
            .push(ProductTag { name: t.name, slug: t.slug });
    }

    let all_links = collection_products::Entity::find()
        .filter(collection_products::Column::ProductId.is_in(product_ids))
        .all(db)
        .await?;

    let col_ids: Vec<Uuid> = all_links.iter().map(|l| l.collection_id).collect();
    let all_cols = if col_ids.is_empty() {
        vec![]
    } else {
        collections::Entity::find()
            .filter(collections::Column::Id.is_in(col_ids))
            .order_by_asc(collections::Column::Position)
            .all(db)
            .await?
    };
    let col_map: HashMap<Uuid, collections::Model> =
        all_cols.into_iter().map(|c| (c.id, c)).collect();

    let mut cols_by_product: HashMap<Uuid, Vec<collections::Model>> = HashMap::new();
    for link in all_links {
        if let Some(col) = col_map.get(&link.collection_id) {
            cols_by_product
                .entry(link.product_id)
                .or_default()
                .push(col.clone());
        }
    }

    let mut variants_by_product: HashMap<Uuid, Vec<VariantDto>> = HashMap::new();
    for v in all_variants {
        variants_by_product
            .entry(v.product_id)
            .or_default()
            .push(v.into());
    }

    let mut images_by_product: HashMap<Uuid, Vec<product_images::Model>> = HashMap::new();
    for img in all_images {
        images_by_product
            .entry(img.product_id)
            .or_default()
            .push(img);
    }

    let manufacturer_ids: Vec<Uuid> = items.iter().filter_map(|p| p.manufacturer_id).collect();
    let all_manufacturers = if manufacturer_ids.is_empty() {
        vec![]
    } else {
        manufacturers_model::Entity::find()
            .filter(manufacturers_model::Column::Id.is_in(manufacturer_ids))
            .all(db)
            .await?
    };
    let mfg_map: HashMap<Uuid, manufacturers_model::Model> =
        all_manufacturers.into_iter().map(|m| (m.id, m)).collect();

    Ok(items
        .into_iter()
        .map(|p| {
            let cols = cols_by_product.remove(&p.id).unwrap_or_default();
            let collection_ids = cols.iter().map(|c| c.id).collect();
            let manufacturer = p
                .manufacturer_id
                .and_then(|mid| mfg_map.get(&mid).cloned());
            let brand = manufacturer
                .as_ref()
                .map(|m| m.name.clone())
                .or(p.brand);
            let mut variants = variants_by_product.remove(&p.id).unwrap_or_default();
            if p.product_type == "digital" {
                for v in &mut variants {
                    v.available_stock = UNLIMITED_STOCK;
                }
            }
            ProductDetail {
                variants,
                images: images_by_product.remove(&p.id).unwrap_or_default(),
                collection_ids,
                collections: cols,
                tags: tags_by_product.remove(&p.id).unwrap_or_default(),
                id: p.id,
                title: p.title,
                slug: p.slug,
                description: p.description,
                brand,
                manufacturer_id: p.manufacturer_id,
                manufacturer,
                ncm: p.ncm,
                origin_code: p.origin_code,
                external_id: p.external_id,
                seo_title: p.seo_title,
                seo_description: p.seo_description,
                status: p.status,
                product_type: p.product_type,
                affiliate_url: p.affiliate_url,
                subscription_only: p.subscription_only,
                price_on_request: p.price_on_request,
                license_mode: p.license_mode,
                metadata: p.metadata,
                created_at: p.created_at,
                updated_at: p.updated_at,
            }
        })
        .collect())
}

async fn sync_product_collections<C: ConnectionTrait>(
    db: &C,
    product_id: Uuid,
    collection_ids: Vec<Uuid>,
) -> Result<()> {
    collection_products::Entity::delete_many()
        .filter(collection_products::Column::ProductId.eq(product_id))
        .exec(db)
        .await?;

    for col_id in collection_ids {
        collection_products::ActiveModel {
            collection_id: Set(col_id),
            product_id: Set(product_id),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

pub async fn list_products(
    ctx: &AppContext,
    only_active: bool,
    filter: ListProductsFilter,
) -> Result<PaginatedProducts> {
    let page = filter.page.unwrap_or(1).max(1);
    let per_page = filter.per_page.unwrap_or(20).clamp(1, 100);

    let mut query = products::Entity::find().order_by_desc(products::Column::CreatedAt);

    if only_active {
        query = query.filter(products::Column::Status.eq("active"));
    } else if let Some(status) = filter.status {
        validate_status(&status)?;
        query = query.filter(products::Column::Status.eq(status));
    }

    if let Some(search) = filter.search {
        let term = search.trim();
        if !term.is_empty() {
            use sea_orm::ExprTrait;
            let escaped = term
                .to_lowercase()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let pattern = format!("%{escaped}%");

            let mut variant_cond = Condition::any()
                .add(
                    Expr::expr(Func::lower(Expr::col(product_variants::Column::Sku)))
                        .like(pattern.clone()),
                )
                .add(
                    Expr::expr(Func::lower(Expr::col(product_variants::Column::Gtin)))
                        .like(pattern.clone()),
                );
            if !only_active {
                variant_cond = variant_cond.add(
                    Expr::expr(Func::lower(Expr::col(product_variants::Column::ExternalId)))
                        .like(pattern.clone()),
                );
            }
            let matching_variant_product_ids: Vec<Uuid> = product_variants::Entity::find()
                .filter(variant_cond)
                .all(&ctx.db)
                .await?
                .into_iter()
                .map(|v| v.product_id)
                .collect();

            let mut cond = Condition::any()
                .add(
                    Expr::expr(Func::lower(Expr::col(products::Column::Title)))
                        .like(pattern.clone()),
                )
                .add(
                    Expr::expr(Func::lower(Expr::col(products::Column::Slug)))
                        .like(pattern.clone()),
                )
                .add(
                    Expr::expr(Func::lower(Expr::col(products::Column::Brand)))
                        .like(pattern.clone()),
                );
            if !only_active {
                cond = cond
                    .add(
                        Expr::expr(Func::lower(Expr::col(products::Column::ExternalId)))
                            .like(pattern.clone()),
                    )
                    .add(
                        Expr::expr(Func::lower(Expr::col(products::Column::Ncm)))
                            .like(pattern),
                    );
            }
            if !matching_variant_product_ids.is_empty() {
                cond = cond.add(products::Column::Id.is_in(matching_variant_product_ids));
            }
            query = query.filter(cond);
        }
    }

    if let Some(mfg_slug) = filter.manufacturer {
        let trimmed = mfg_slug.trim();
        if !trimmed.is_empty() {
            if let Some(mfg) = manufacturers_model::Entity::find()
                .filter(manufacturers_model::Column::Slug.eq(trimmed))
                .one(&ctx.db)
                .await?
            {
                query = query.filter(products::Column::ManufacturerId.eq(mfg.id));
            } else {
                return Ok(PaginatedProducts {
                    items: vec![],
                    page,
                    per_page,
                    total: 0,
                });
            }
        }
    }

    if let Some(col_slug) = filter.collection {
        let trimmed = col_slug.trim();
        if !trimmed.is_empty() {
            if let Some(col) = collections::Entity::find()
                .filter(collections::Column::Slug.eq(trimmed))
                .one(&ctx.db)
                .await?
            {
                let under = crate::services::collections::subtree(
                    &collections::Entity::find().all(&ctx.db).await?,
                    col.id,
                );
                let links = collection_products::Entity::find()
                    .filter(collection_products::Column::CollectionId.is_in(under))
                    .all(&ctx.db)
                    .await?;
                let pids: Vec<Uuid> = links.into_iter().map(|l| l.product_id).collect();
                if pids.is_empty() {
                    return Ok(PaginatedProducts {
                        items: vec![],
                        page,
                        per_page,
                        total: 0,
                    });
                }
                query = query.filter(products::Column::Id.is_in(pids));
            } else {
                return Ok(PaginatedProducts {
                    items: vec![],
                    page,
                    per_page,
                    total: 0,
                });
            }
        }
    }

    if let Some(tag) = filter.tag {
        let slug = tag.trim();
        if !slug.is_empty() {
            let pids: Vec<Uuid> = product_tags::Entity::find()
                .filter(product_tags::Column::Slug.eq(slug))
                .all(&ctx.db)
                .await?
                .into_iter()
                .map(|t| t.product_id)
                .collect();
            if pids.is_empty() {
                return Ok(PaginatedProducts {
                    items: vec![],
                    page,
                    per_page,
                    total: 0,
                });
            }
            query = query.filter(products::Column::Id.is_in(pids));
        }
    }

    let paginator = query.paginate(&ctx.db, per_page);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = hydrate_products(&ctx.db, rows).await?;

    Ok(PaginatedProducts {
        items,
        page,
        per_page,
        total,
    })
}

pub async fn get_product_by_id(ctx: &AppContext, id: Uuid) -> Result<ProductDetail> {
    let product = products::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut hydrated = hydrate_products(&ctx.db, vec![product]).await?;
    hydrated.pop().ok_or_else(|| Error::NotFound)
}

pub async fn get_active_product_by_slug(ctx: &AppContext, slug: &str) -> Result<ProductDetail> {
    let product = products::Entity::find()
        .filter(products::Column::Slug.eq(slug))
        .filter(products::Column::Status.eq("active"))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut hydrated = hydrate_products(&ctx.db, vec![product]).await?;
    hydrated.pop().ok_or_else(|| Error::NotFound)
}

pub async fn list_storefront_products(
    ctx: &AppContext,
    filter: ListProductsFilter,
) -> Result<PaginatedStorefrontProducts> {
    let mut page: PaginatedStorefrontProducts = list_products(ctx, true, filter).await?.into();
    crate::services::reviews::attach_ratings(ctx, &mut page.items).await?;
    Ok(page)
}

const PREVIEW_TTL_SECS: i64 = 3600;

fn preview_signature(product_id: Uuid, exp: i64) -> Result<String> {
    Ok(crate::services::webhooks::compute_hmac_sha256_hex(
        &crate::plugins::crypto::signing_key()?,
        format!("product-preview.{product_id}.{exp}").as_bytes(),
    ))
}

fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Store path that shows the product as the shop would, even as a draft.
/// The link lasts one hour and works for that product only.
pub async fn preview_path(ctx: &AppContext, id: Uuid) -> Result<String> {
    let product = get_product_by_id(ctx, id).await?;
    let exp = Utc::now().timestamp() + PREVIEW_TTL_SECS;
    Ok(format!(
        "/p/{}?preview={exp}.{}",
        product.slug,
        preview_signature(product.id, exp)?
    ))
}

/// The product by slug for a preview link, whatever its status.
pub async fn get_preview_product_by_slug(
    ctx: &AppContext,
    slug: &str,
    token: &str,
) -> Result<StorefrontProductDetail> {
    let product = products::Entity::find()
        .filter(products::Column::Slug.eq(slug))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    let (exp, sig) = token.split_once('.').ok_or_else(|| Error::NotFound)?;
    let exp: i64 = exp.parse().map_err(|_| Error::NotFound)?;
    if exp < Utc::now().timestamp() || !same_text(sig, &preview_signature(product.id, exp)?) {
        return Err(Error::NotFound);
    }
    let mut hydrated = hydrate_products(&ctx.db, vec![product]).await?;
    let mut detail: StorefrontProductDetail = hydrated.pop().ok_or_else(|| Error::NotFound)?.into();
    crate::services::reviews::attach_ratings(ctx, std::slice::from_mut(&mut detail)).await?;
    Ok(detail)
}

pub async fn get_storefront_product_by_slug(
    ctx: &AppContext,
    slug: &str,
) -> Result<StorefrontProductDetail> {
    let mut detail: StorefrontProductDetail = get_active_product_by_slug(ctx, slug).await?.into();
    crate::services::reviews::attach_ratings(ctx, std::slice::from_mut(&mut detail)).await?;
    Ok(detail)
}

fn product_audit_snapshot(p: &ProductDetail) -> Value {
    json!({
        "title": p.title,
        "slug": p.slug,
        "description": p.description,
        "brand": p.brand,
        "manufacturer_id": p.manufacturer_id,
        "ncm": p.ncm,
        "origin_code": p.origin_code,
        "external_id": p.external_id,
        "seo_title": p.seo_title,
        "seo_description": p.seo_description,
        "status": p.status,
        "product_type": p.product_type,
        "affiliate_url": p.affiliate_url,
        "metadata": p.metadata,
        "collection_ids": p.collection_ids,
        "tags": p.tags.iter().map(|t| &t.name).collect::<Vec<_>>(),
    })
}

fn variant_audit_snapshot(v: &product_variants::Model) -> Value {
    json!({
        "sku": v.sku,
        "title": v.title,
        "price_cents": v.price_cents,
        "compare_at_price_cents": v.compare_at_price_cents,
        "cost_cents": v.cost_cents,
        "gtin": v.gtin,
        "external_id": v.external_id,
        "stock_quantity": v.stock_quantity,
        "weight_grams": v.weight_grams,
        "length_cm": v.length_cm,
        "width_cm": v.width_cm,
        "height_cm": v.height_cm,
        "image_url": v.image_url,
        "attributes": v.attributes,
    })
}

pub async fn create_product(
    ctx: &AppContext,
    input: CreateProductInput,
    actor: &AuditActor,
) -> Result<ProductDetail> {
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return Err(Error::BadRequest("title is required".to_string()));
    }

    let slug = match input.slug {
        Some(raw) if !raw.trim().is_empty() => slugify(&raw),
        _ => slugify(&title),
    };
    if slug.is_empty() {
        return Err(Error::BadRequest("could not derive a valid slug".to_string()));
    }

    let status = input.status.unwrap_or_else(|| "draft".to_string());
    validate_status(&status)?;
    let product_type = input.product_type.unwrap_or_else(|| "physical".to_string());
    validate_product_type(&product_type)?;
    let affiliate = product_type == AFFILIATE_PRODUCT_TYPE;
    let affiliate_url = if affiliate {
        Some(validate_affiliate_url(input.affiliate_url.as_deref())?)
    } else {
        None
    };
    let subscription_only = input.subscription_only.unwrap_or(false);
    check_subscription_only(subscription_only, &product_type)?;
    let license_mode = input.license_mode.unwrap_or_else(|| "none".to_string());
    crate::services::license_keys::check_license_mode(&license_mode, &product_type)?;

    let existing = products::Entity::find()
        .filter(products::Column::Slug.eq(&slug))
        .one(&ctx.db)
        .await?;
    if existing.is_some() {
        return Err(Error::BadRequest(format!("slug '{slug}' already exists")));
    }

    let ncm = validate_ncm(input.ncm.as_deref())?;
    let origin_code = validate_origin_code(input.origin_code.as_deref())?;
    let external_id = normalize_external_id(input.external_id.as_deref())?;
    if let Some(ref ext) = external_id {
        if products::Entity::find()
            .filter(products::Column::ExternalId.eq(ext))
            .one(&ctx.db)
            .await?
            .is_some()
        {
            return Err(Error::BadRequest(format!(
                "product external_id '{ext}' already exists"
            )));
        }
    }

    // Resolve fabricante: manufacturer_id tem precedência; senão, brand cria/vincula fabricante
    let (manufacturer_id, brand) = if let Some(mid) = input.manufacturer_id {
        let mfg = manufacturers_model::Entity::find_by_id(mid)
            .one(&ctx.db)
            .await?
            .ok_or_else(|| Error::BadRequest("manufacturer not found".to_string()))?;
        (Some(mfg.id), Some(mfg.name))
    } else if let Some(raw_brand) = input.brand.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let mfg = manufacturers::find_or_create_by_name(&ctx.db, raw_brand).await?;
        (Some(mfg.id), Some(mfg.name))
    } else {
        (None, None)
    };

    let txn = ctx.db.begin().await?;
    let now = Utc::now().fixed_offset();
    let model = products::ActiveModel {
        id: Set(Uuid::new_v4()),
        title: Set(title),
        slug: Set(slug),
        description: Set(input.description),
        brand: Set(brand),
        manufacturer_id: Set(manufacturer_id),
        ncm: Set(ncm),
        origin_code: Set(origin_code),
        external_id: Set(external_id),
        seo_title: Set(input.seo_title),
        seo_description: Set(input.seo_description),
        status: Set(status),
        product_type: Set(product_type),
        affiliate_url: Set(affiliate_url),
        subscription_only: Set(subscription_only),
        price_on_request: Set(!affiliate && input.price_on_request.unwrap_or(false)),
        license_mode: Set(license_mode),
        metadata: Set(input.metadata.unwrap_or_else(|| serde_json::json!({}))),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&txn)
    .await?;

    if let Some(col_ids) = input.collection_ids {
        sync_product_collections(&txn, model.id, col_ids).await?;
    }
    if let Some(tags) = input.tags {
        sync_product_tags(&txn, model.id, tags).await?;
    }

    events::publish(
        &txn,
        DomainEventInput::new(
            events::PRODUCT_CREATED,
            "product",
            model.id,
            json!({
                "id": model.id,
                "title": model.title,
                "slug": model.slug,
                "brand": model.brand,
                "manufacturer_id": model.manufacturer_id,
                "ncm": model.ncm,
                "origin_code": model.origin_code,
                "status": model.status,
                "created_at": model.created_at.to_rfc3339(),
            }),
        ),
    )
    .await?;

    let detail = hydrate_products(&txn, vec![model])
        .await?
        .pop()
        .ok_or_else(|| Error::NotFound)?;
    let changes = audit::diff_objects(&json!({}), &product_audit_snapshot(&detail));
    audit::record(
        &txn,
        actor,
        "product.create",
        "product",
        detail.id.to_string(),
        changes,
    )
    .await?;

    txn.commit().await?;
    Ok(detail)
}

pub async fn update_product(
    ctx: &AppContext,
    id: Uuid,
    input: UpdateProductInput,
    actor: &AuditActor,
) -> Result<ProductDetail> {
    let txn = ctx.db.begin().await?;
    let existing = products::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before_detail = hydrate_products(&txn, vec![existing.clone()])
        .await?
        .pop()
        .ok_or_else(|| Error::NotFound)?;
    let before_snap = product_audit_snapshot(&before_detail);

    if input.product_type.as_deref() == Some(AFFILIATE_PRODUCT_TYPE)
        && existing.product_type != AFFILIATE_PRODUCT_TYPE
    {
        if before_detail.variants.iter().any(|variant| variant.reserved_quantity > 0) {
            return Err(Error::BadRequest(
                "clear stock reservations before converting this product to affiliate".to_string(),
            ));
        }
        let plans = subscription_plans::Entity::find()
            .filter(subscription_plans::Column::VariantId.is_in(before_detail.variants.iter().map(|v| v.id)))
            .all(&txn)
            .await?;
        if subscriptions::Entity::find()
            .filter(subscriptions::Column::PlanId.is_in(plans.into_iter().map(|plan| plan.id)))
            .filter(subscriptions::Column::Status.ne("canceled"))
            .one(&txn)
            .await?
            .is_some()
        {
            return Err(Error::BadRequest(
                "end all open subscriptions before converting this product to affiliate".to_string(),
            ));
        }
    }

    let mut active: products::ActiveModel = existing.into();

    if let Some(title) = input.title {
        let trimmed = title.trim().to_string();
        if trimmed.is_empty() {
            return Err(Error::BadRequest("title cannot be empty".to_string()));
        }
        active.title = Set(trimmed);
    }

    if let Some(raw_slug) = input.slug {
        let slug = slugify(&raw_slug);
        if slug.is_empty() {
            return Err(Error::BadRequest("slug cannot be empty".to_string()));
        }
        let conflict = products::Entity::find()
            .filter(products::Column::Slug.eq(&slug))
            .filter(products::Column::Id.ne(id))
            .one(&txn)
            .await?;
        if conflict.is_some() {
            return Err(Error::BadRequest(format!("slug '{slug}' already exists")));
        }
        active.slug = Set(slug);
    }

    if let Some(description) = input.description {
        active.description = Set(Some(description));
    }

    match input.manufacturer_id {
        Some(Some(mid)) => {
            let mfg = manufacturers_model::Entity::find_by_id(mid)
                .one(&txn)
                .await?
                .ok_or_else(|| Error::BadRequest("manufacturer not found".to_string()))?;
            active.manufacturer_id = Set(Some(mfg.id));
            active.brand = Set(Some(mfg.name));
        }
        Some(None) => {
            if let Some(raw_brand) = input.brand.as_deref().map(str::trim).filter(|s| !s.is_empty())
            {
                let mfg = manufacturers::find_or_create_by_name(&txn, raw_brand).await?;
                active.manufacturer_id = Set(Some(mfg.id));
                active.brand = Set(Some(mfg.name));
            } else {
                active.manufacturer_id = Set(None);
                active.brand = Set(None);
            }
        }
        None => {
            if let Some(raw_brand) = input.brand {
                let trimmed = raw_brand.trim();
                if trimmed.is_empty() {
                    active.manufacturer_id = Set(None);
                    active.brand = Set(None);
                } else {
                    let mfg = manufacturers::find_or_create_by_name(&txn, trimmed).await?;
                    active.manufacturer_id = Set(Some(mfg.id));
                    active.brand = Set(Some(mfg.name));
                }
            }
        }
    }

    if let Some(raw_ncm) = input.ncm {
        active.ncm = Set(validate_ncm(Some(&raw_ncm))?);
    }
    if let Some(raw_origin) = input.origin_code {
        active.origin_code = Set(validate_origin_code(Some(&raw_origin))?);
    }
    if let Some(raw_ext) = input.external_id {
        let ext = normalize_external_id(Some(&raw_ext))?;
        if let Some(ref ext_val) = ext {
            if products::Entity::find()
                .filter(products::Column::ExternalId.eq(ext_val))
                .filter(products::Column::Id.ne(id))
                .one(&txn)
                .await?
                .is_some()
            {
                return Err(Error::BadRequest(format!(
                    "product external_id '{ext_val}' already exists"
                )));
            }
        }
        active.external_id = Set(ext);
    }

    if let Some(seo_title) = input.seo_title {
        active.seo_title = Set(if seo_title.trim().is_empty() { None } else { Some(seo_title) });
    }
    if let Some(seo_description) = input.seo_description {
        active.seo_description = Set(if seo_description.trim().is_empty() {
            None
        } else {
            Some(seo_description)
        });
    }

    if let Some(status) = input.status {
        validate_status(&status)?;
        active.status = Set(status);
    }

    if let Some(product_type) = input.product_type {
        validate_product_type(&product_type)?;
        if product_type != "digital" {
            let files = crate::models::product_files::Entity::find()
                .filter(crate::models::product_files::Column::ProductId.eq(id))
                .count(&txn)
                .await?;
            if files > 0 {
                return Err(Error::BadRequest(
                    "remove the product's files before switching away from digital".to_string(),
                ));
            }
        }
        // Subscriptions and license keys are available only for digital products.
        if product_type != "digital" {
            active.subscription_only = Set(false);
            active.license_mode = Set("none".to_string());
        }
        active.product_type = Set(product_type);
    }

    let product_type = active.product_type.clone().unwrap();
    if product_type == AFFILIATE_PRODUCT_TYPE {
        let current_url = active.affiliate_url.clone().unwrap();
        let affiliate_url = input.affiliate_url.as_deref().or(current_url.as_deref());
        active.affiliate_url = Set(Some(validate_affiliate_url(affiliate_url)?));
        active.price_on_request = Set(false);
    } else if active.affiliate_url.clone().unwrap().is_some() {
        active.affiliate_url = Set(None);
    }
    if let Some(on) = input.price_on_request.filter(|_| product_type != AFFILIATE_PRODUCT_TYPE) {
        active.price_on_request = Set(on);
    }
    if let Some(on) = input.subscription_only {
        // Saving a physical product with the box off is not an error.
        check_subscription_only(on, &product_type)?;
        active.subscription_only = Set(on);
    }

    if let Some(mode) = input.license_mode {
        crate::services::license_keys::check_license_mode(&mode, &product_type)?;
        active.license_mode = Set(mode);
    }

    if let Some(metadata) = input.metadata {
        active.metadata = Set(metadata);
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&txn).await?;

    if let Some(col_ids) = input.collection_ids {
        sync_product_collections(&txn, id, col_ids).await?;
    }
    if let Some(tags) = input.tags {
        sync_product_tags(&txn, id, tags).await?;
    }

    events::publish(
        &txn,
        DomainEventInput::new(
            events::PRODUCT_UPDATED,
            "product",
            updated.id,
            json!({
                "id": updated.id,
                "title": updated.title,
                "slug": updated.slug,
                "brand": updated.brand,
                "manufacturer_id": updated.manufacturer_id,
                "ncm": updated.ncm,
                "origin_code": updated.origin_code,
                "status": updated.status,
                "updated_at": updated.updated_at.to_rfc3339(),
            }),
        ),
    )
    .await?;

    let detail = hydrate_products(&txn, vec![updated])
        .await?
        .pop()
        .ok_or_else(|| Error::NotFound)?;
    let diff = audit::diff_objects(&before_snap, &product_audit_snapshot(&detail));
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        audit::record(
            &txn,
            actor,
            "product.update",
            "product",
            id.to_string(),
            diff,
        )
        .await?;
    }

    txn.commit().await?;
    Ok(detail)
}

/// Prepares variants for deletion. Order history is permanent, so it blocks the deletion;
/// cart lines are disposable and are removed.
async fn release_variants(
    txn: &DatabaseTransaction,
    variant_ids: Vec<Uuid>,
    blocked_message: &str,
) -> Result<()> {
    if variant_ids.is_empty() {
        return Ok(());
    }
    let ordered = order_items::Entity::find()
        .filter(order_items::Column::VariantId.is_in(variant_ids.clone()))
        .count(txn)
        .await?;
    if ordered > 0 {
        return Err(Error::BadRequest(blocked_message.to_string()));
    }
    cart_items::Entity::delete_many()
        .filter(cart_items::Column::VariantId.is_in(variant_ids))
        .exec(txn)
        .await?;
    Ok(())
}

pub async fn delete_product(ctx: &AppContext, id: Uuid, actor: &AuditActor) -> Result<()> {
    let file_ids = crate::services::product_files::ids_of_product(ctx, id).await?;
    let txn = ctx.db.begin().await?;

    let existing = products::Entity::find_by_id(id)
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let variant_ids = product_variants::Entity::find()
        .filter(product_variants::Column::ProductId.eq(id))
        .all(&txn)
        .await?
        .into_iter()
        .map(|v| v.id)
        .collect();
    release_variants(
        &txn,
        variant_ids,
        "this product has orders and cannot be deleted; change its status to 'archived' to remove it from the store",
    )
    .await?;

    let result = products::Entity::delete_by_id(id).exec(&txn).await?;
    if result.rows_affected == 0 {
        return Err(Error::NotFound);
    }

    events::publish(
        &txn,
        DomainEventInput::new(
            events::PRODUCT_DELETED,
            "product",
            existing.id,
            json!({
                "id": existing.id,
                "title": existing.title,
                "slug": existing.slug,
                "deleted_at": Utc::now().fixed_offset().to_rfc3339(),
            }),
        ),
    )
    .await?;

    audit::record(
        &txn,
        actor,
        "product.delete",
        "product",
        id.to_string(),
        json!({
            "title": { "before": existing.title, "after": Value::Null },
            "slug": { "before": existing.slug, "after": Value::Null },
            "status": { "before": existing.status, "after": Value::Null },
        }),
    )
    .await?;

    txn.commit().await?;
    // The rows went with the product (cascade); now the bytes.
    crate::services::product_files::remove_bytes(ctx, &file_ids).await;
    Ok(())
}

pub async fn create_variant(
    ctx: &AppContext,
    product_id: Uuid,
    input: CreateVariantInput,
    actor: &AuditActor,
) -> Result<VariantDto> {
    let sku = input.sku.trim().to_uppercase();
    let title = input.title.trim().to_string();
    if sku.is_empty() || title.is_empty() {
        return Err(Error::BadRequest("sku and title are required".to_string()));
    }
    if input.price_cents < 0 {
        return Err(Error::BadRequest(
            "price_cents must be zero or positive".to_string(),
        ));
    }
    if let Some(cost_cents) = input.cost_cents {
        if cost_cents < 0 {
            return Err(Error::BadRequest(
                "cost_cents must be zero or positive".to_string(),
            ));
        }
    }
    let gtin = validate_gtin(input.gtin.as_deref())?;
    let external_id = normalize_external_id(input.external_id.as_deref())?;
    if let Some(ref ext) = external_id {
        if product_variants::Entity::find()
            .filter(product_variants::Column::ExternalId.eq(ext))
            .one(&ctx.db)
            .await?
            .is_some()
        {
            return Err(Error::BadRequest(format!(
                "variant external_id '{ext}' already exists"
            )));
        }
    }

    let stock_quantity = input.stock_quantity.unwrap_or(0);
    if stock_quantity < 0 {
        return Err(Error::BadRequest(
            "stock_quantity must be zero or positive".to_string(),
        ));
    }

    let conflict = product_variants::Entity::find()
        .filter(product_variants::Column::Sku.eq(&sku))
        .one(&ctx.db)
        .await?;
    if conflict.is_some() {
        return Err(Error::BadRequest(format!("sku '{sku}' already exists")));
    }

    let txn = ctx.db.begin().await?;
    let product = products::Entity::find_by_id(product_id)
        .lock_shared()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if product.product_type == AFFILIATE_PRODUCT_TYPE {
        return Err(Error::BadRequest(
            "affiliate products are sold by a marketplace and do not need variants".to_string(),
        ));
    }
    let now = Utc::now().fixed_offset();
    let variant = product_variants::ActiveModel {
        id: Set(Uuid::new_v4()),
        product_id: Set(product_id),
        sku: Set(sku),
        title: Set(title),
        price_cents: Set(input.price_cents),
        compare_at_price_cents: Set(input.compare_at_price_cents),
        cost_cents: Set(input.cost_cents),
        gtin: Set(gtin),
        external_id: Set(external_id),
        stock_quantity: Set(stock_quantity),
        reserved_quantity: Set(0),
        weight_grams: Set(input.weight_grams.unwrap_or(0).max(0)),
        length_cm: Set(input.length_cm.unwrap_or(0).max(0)),
        width_cm: Set(input.width_cm.unwrap_or(0).max(0)),
        height_cm: Set(input.height_cm.unwrap_or(0).max(0)),
        image_url: Set(input.image_url.filter(|s| !s.trim().is_empty())),
        attributes: Set(input.attributes.unwrap_or_else(|| serde_json::json!({}))),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&txn)
    .await?;

    let mut changes = audit::diff_objects(&json!({}), &variant_audit_snapshot(&variant));
    if let Some(obj) = changes.as_object_mut() {
        obj.insert("product_id".to_string(), json!(product_id));
    }
    audit::record(
        &txn,
        actor,
        "variant.create",
        "variant",
        variant.id.to_string(),
        changes,
    )
    .await?;

    if variant.stock_quantity > 0 {
        events::publish(
            &txn,
            DomainEventInput::new(
                events::STOCK_CHANGED,
                "product_variant",
                variant.id,
                json!({
                    "variant_id": variant.id,
                    "product_id": variant.product_id,
                    "sku": variant.sku,
                    "previous_stock_quantity": 0,
                    "stock_quantity": variant.stock_quantity,
                    "previous_reserved_quantity": 0,
                    "reserved_quantity": variant.reserved_quantity,
                    "available_stock": variant.available_stock(),
                    "reason": "variant_created",
                }),
            ),
        )
        .await?;

        audit::record_stock_change(
            &txn,
            actor,
            StockChangeEntry {
                variant_id: variant.id,
                product_id,
                sku: &variant.sku,
                reason: "initial_stock",
                stock_before: 0,
                stock_after: variant.stock_quantity,
                reserved_before: 0,
                reserved_after: 0,
                order_id: None,
            },
        )
        .await?;
    }

    txn.commit().await?;
    Ok(variant.into())
}

pub async fn update_variant(
    ctx: &AppContext,
    product_id: Uuid,
    variant_id: Uuid,
    input: UpdateVariantInput,
    actor: &AuditActor,
) -> Result<VariantDto> {
    let txn = ctx.db.begin().await?;
    let existing = product_variants::Entity::find_by_id(variant_id)
        .filter(product_variants::Column::ProductId.eq(product_id))
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before_snap = variant_audit_snapshot(&existing);
    let stock_before = existing.stock_quantity;
    let reserved = existing.reserved_quantity;
    let mut active: product_variants::ActiveModel = existing.into();

    if let Some(raw_sku) = input.sku {
        let sku = raw_sku.trim().to_uppercase();
        if sku.is_empty() {
            return Err(Error::BadRequest("sku cannot be empty".to_string()));
        }
        let conflict = product_variants::Entity::find()
            .filter(product_variants::Column::Sku.eq(&sku))
            .filter(product_variants::Column::Id.ne(variant_id))
            .one(&txn)
            .await?;
        if conflict.is_some() {
            return Err(Error::BadRequest(format!("sku '{sku}' already exists")));
        }
        active.sku = Set(sku);
    }

    if let Some(title) = input.title {
        let trimmed = title.trim().to_string();
        if trimmed.is_empty() {
            return Err(Error::BadRequest("title cannot be empty".to_string()));
        }
        active.title = Set(trimmed);
    }

    if let Some(price_cents) = input.price_cents {
        if price_cents < 0 {
            return Err(Error::BadRequest(
                "price_cents must be zero or positive".to_string(),
            ));
        }
        active.price_cents = Set(price_cents);
    }

    if let Some(compare_at) = input.compare_at_price_cents {
        active.compare_at_price_cents = Set(if compare_at > 0 { Some(compare_at) } else { None });
    }

    if let Some(maybe_cost) = input.cost_cents {
        if let Some(cost_cents) = maybe_cost {
            if cost_cents < 0 {
                return Err(Error::BadRequest(
                    "cost_cents must be zero or positive".to_string(),
                ));
            }
            active.cost_cents = Set(Some(cost_cents));
        } else {
            active.cost_cents = Set(None);
        }
    }

    if let Some(raw_gtin) = input.gtin {
        active.gtin = Set(validate_gtin(Some(&raw_gtin))?);
    }

    if let Some(raw_ext) = input.external_id {
        let ext = normalize_external_id(Some(&raw_ext))?;
        if let Some(ref ext_val) = ext {
            if product_variants::Entity::find()
                .filter(product_variants::Column::ExternalId.eq(ext_val))
                .filter(product_variants::Column::Id.ne(variant_id))
                .one(&ctx.db)
                .await?
                .is_some()
            {
                return Err(Error::BadRequest(format!(
                    "variant external_id '{ext_val}' already exists"
                )));
            }
        }
        active.external_id = Set(ext);
    }

    if let Some(stock_quantity) = input.stock_quantity {
        if stock_quantity != stock_before {
            let product = products::Entity::find_by_id(product_id)
                .lock_shared()
                .one(&txn)
                .await?
                .ok_or_else(|| Error::NotFound)?;
            if product.product_type == AFFILIATE_PRODUCT_TYPE {
                return Err(Error::BadRequest("affiliate products have no local stock".to_string()));
            }
        }
        if stock_quantity < reserved {
            return Err(Error::BadRequest(format!(
                "stock_quantity cannot be lower than reserved_quantity ({reserved})"
            )));
        }
        active.stock_quantity = Set(stock_quantity);
    }

    if let Some(w) = input.weight_grams {
        active.weight_grams = Set(w.max(0));
    }
    if let Some(l) = input.length_cm {
        active.length_cm = Set(l.max(0));
    }
    if let Some(w) = input.width_cm {
        active.width_cm = Set(w.max(0));
    }
    if let Some(h) = input.height_cm {
        active.height_cm = Set(h.max(0));
    }
    if let Some(img) = input.image_url {
        active.image_url = Set(if img.trim().is_empty() { None } else { Some(img) });
    }

    if let Some(attributes) = input.attributes {
        active.attributes = Set(attributes);
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&txn).await?;

    let mut diff = audit::diff_objects(&before_snap, &variant_audit_snapshot(&updated));
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        if let Some(obj) = diff.as_object_mut() {
            obj.insert("product_id".to_string(), json!(product_id));
            obj.entry("sku".to_string())
                .or_insert_with(|| json!(updated.sku));
        }
        audit::record(
            &txn,
            actor,
            "variant.update",
            "variant",
            updated.id.to_string(),
            diff,
        )
        .await?;
    }

    if updated.stock_quantity != stock_before {
        events::publish(
            &txn,
            DomainEventInput::new(
                events::STOCK_CHANGED,
                "product_variant",
                updated.id,
                json!({
                    "variant_id": updated.id,
                    "product_id": updated.product_id,
                    "sku": updated.sku,
                    "previous_stock_quantity": stock_before,
                    "stock_quantity": updated.stock_quantity,
                    "previous_reserved_quantity": reserved,
                    "reserved_quantity": updated.reserved_quantity,
                    "available_stock": updated.available_stock(),
                    "reason": "manual_update",
                }),
            ),
        )
        .await?;

        let reason = input
            .stock_reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("manual_adjustment");
        audit::record_stock_change(
            &txn,
            actor,
            StockChangeEntry {
                variant_id: updated.id,
                product_id,
                sku: &updated.sku,
                reason,
                stock_before,
                stock_after: updated.stock_quantity,
                reserved_before: reserved,
                reserved_after: updated.reserved_quantity,
                order_id: None,
            },
        )
        .await?;
    }

    txn.commit().await?;
    Ok(updated.into())
}

pub async fn delete_variant(
    ctx: &AppContext,
    product_id: Uuid,
    variant_id: Uuid,
    actor: &AuditActor,
) -> Result<()> {
    let existing = product_variants::Entity::find_by_id(variant_id)
        .filter(product_variants::Column::ProductId.eq(product_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let txn = ctx.db.begin().await?;
    release_variants(
        &txn,
        vec![existing.id],
        "this variant has orders and cannot be deleted; set its stock to 0 to stop selling it",
    )
    .await?;
    product_variants::Entity::delete_by_id(existing.id)
        .exec(&txn)
        .await?;

    audit::record(
        &txn,
        actor,
        "variant.delete",
        "variant",
        existing.id.to_string(),
        json!({
            "product_id": product_id,
            "sku": { "before": existing.sku, "after": Value::Null },
            "title": { "before": existing.title, "after": Value::Null },
            "price_cents": { "before": existing.price_cents, "after": Value::Null },
            "stock_quantity": { "before": existing.stock_quantity, "after": Value::Null },
        }),
    )
    .await?;

    txn.commit().await?;
    Ok(())
}

pub async fn save_product_image(
    ctx: &AppContext,
    product_id: Uuid,
    original_filename: &str,
    bytes: Vec<u8>,
    position: i32,
) -> Result<product_images::Model> {
    products::Entity::find_by_id(product_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let prefix = format!("products/{product_id}");
    let asset = media::upload_media(ctx, &prefix, original_filename, bytes, None).await?;

    let model = product_images::ActiveModel {
        id: Set(Uuid::new_v4()),
        product_id: Set(product_id),
        url: Set(asset.url),
        position: Set(position),
        created_at: Set(Utc::now().fixed_offset()),
    }
    .insert(&ctx.db)
    .await?;

    Ok(model)
}

pub async fn attach_media_to_product(
    ctx: &AppContext,
    product_id: Uuid,
    media_id: Uuid,
    position: i32,
) -> Result<product_images::Model> {
    products::Entity::find_by_id(product_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let asset = media_assets::Entity::find_by_id(media_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let model = product_images::ActiveModel {
        id: Set(Uuid::new_v4()),
        product_id: Set(product_id),
        url: Set(asset.url),
        position: Set(position),
        created_at: Set(Utc::now().fixed_offset()),
    }
    .insert(&ctx.db)
    .await?;

    Ok(model)
}

pub async fn reorder_product_images(
    ctx: &AppContext,
    product_id: Uuid,
    image_ids: Vec<Uuid>,
) -> Result<Vec<product_images::Model>> {
    for (idx, image_id) in image_ids.into_iter().enumerate() {
        if let Some(img) = product_images::Entity::find_by_id(image_id)
            .filter(product_images::Column::ProductId.eq(product_id))
            .one(&ctx.db)
            .await?
        {
            let mut active: product_images::ActiveModel = img.into();
            active.position = Set(idx as i32);
            active.update(&ctx.db).await?;
        }
    }

    let ordered = product_images::Entity::find()
        .filter(product_images::Column::ProductId.eq(product_id))
        .order_by_asc(product_images::Column::Position)
        .order_by_asc(product_images::Column::CreatedAt)
        .all(&ctx.db)
        .await?;
    Ok(ordered)
}

pub async fn delete_product_image(
    ctx: &AppContext,
    product_id: Uuid,
    image_id: Uuid,
) -> Result<()> {
    let image = product_images::Entity::find_by_id(image_id)
        .filter(product_images::Column::ProductId.eq(product_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    product_images::Entity::delete_by_id(image.id)
        .exec(&ctx.db)
        .await?;

    if let Some(rel_path) = image.url.strip_prefix("/media/") {
        let file_path = crate::services::storage::media_dir(ctx).join(rel_path);
        let _ = tokio::fs::remove_file(file_path).await;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn slugify_folds_accents() {
        assert_eq!(slugify("Acessórios"), "acessorios");
        assert_eq!(slugify("Console portátil"), "console-portatil");
        assert_eq!(slugify("Pão de Açúcar"), "pao-de-acucar");
        assert_eq!(super::legacy_slugify("Promoção"), "promo-o");
    }

    use chrono::Utc;
    use serde_json::{json, Value};

    use super::*;
    use crate::{
        models::{manufacturers as mfg_model, order_items, users},
        services::{
            account,
            cart::{CartItemView, CartView},
            checkout::{
                OrderDetail, PaginatedOrders, PaginatedStorefrontOrders, StorefrontOrderDetail,
            },
        },
    };

    /// Verifica recursivamente que nenhuma chave proibida aparece em qualquer nível de um JSON.
    fn assert_no_forbidden_keys(val: &Value, forbidden: &[&str], path: &str) {
        match val {
            Value::Object(map) => {
                for (k, v) in map {
                    assert!(
                        !forbidden.contains(&k.as_str()),
                        "forbidden key '{k}' leaked into storefront payload at {path}.{k}"
                    );
                    assert_no_forbidden_keys(v, forbidden, &format!("{path}.{k}"));
                }
            }
            Value::Array(arr) => {
                for (idx, item) in arr.iter().enumerate() {
                    assert_no_forbidden_keys(item, forbidden, &format!("{path}[{idx}]"));
                }
            }
            _ => {}
        }
    }

    #[test]
    fn affiliate_url_keeps_the_original_tracking_parameters() {
        let link = "https://marketplace.example/item?ref=Store%2F42&campaign=first#details";
        assert_eq!(validate_affiliate_url(Some(&format!(" {link} "))).unwrap(), link);
        assert!(validate_affiliate_url(Some("http://marketplace.example/item")).is_ok());
        assert!(validate_affiliate_url(Some("HTTPS://marketplace.example/item")).is_ok());
    }

    #[test]
    fn affiliate_url_rejects_missing_or_unsafe_links() {
        assert!(validate_affiliate_url(None).is_err());
        for link in [
            "", "   ", "/item", "//marketplace.example/item", "ftp://marketplace.example/item",
            "javascript:alert(1)", "https://", "https:///item", "https://user:pass@marketplace.example/item",
            "https://@marketplace.example/item",
            "https://marketplace.example/a b", "https://marketplace.example/a\nb",
            "https://marketplace.example\\item",
        ] {
            assert!(validate_affiliate_url(Some(link)).is_err(), "accepted {link:?}");
        }
    }

    #[test]
    fn affiliate_url_checks_the_byte_limit() {
        let prefix = "https://marketplace.example/?ref=";
        let max = format!("{prefix}{}", "a".repeat(MAX_AFFILIATE_URL_BYTES - prefix.len()));
        assert!(validate_affiliate_url(Some(&max)).is_ok());
        assert!(validate_affiliate_url(Some(&format!("{max}a"))).is_err());
    }

    #[test]
    fn gtin_validation_accepts_valid_codes_and_rejects_bad_check_digits() {
        assert_eq!(validate_gtin(None).unwrap(), None);
        assert_eq!(validate_gtin(Some("   ")).unwrap(), None);
        assert_eq!(validate_gtin(Some("96385074")).unwrap(), Some("96385074".into()));
        assert_eq!(
            validate_gtin(Some("036000291452")).unwrap(),
            Some("036000291452".into())
        );
        assert_eq!(
            validate_gtin(Some("4006381333931")).unwrap(),
            Some("4006381333931".into())
        );
        assert_eq!(
            validate_gtin(Some("7891000315507")).unwrap(),
            Some("7891000315507".into())
        );
        assert_eq!(
            validate_gtin(Some("10012345678902")).unwrap(),
            Some("10012345678902".into())
        );

        // Dígito verificador incorreto
        assert!(validate_gtin(Some("4006381333932")).is_err());
        assert!(validate_gtin(Some("036000291459")).is_err());
        assert!(validate_gtin(Some("96385070")).is_err());
        // Tamanhos inválidos e caracteres não numéricos
        assert!(validate_gtin(Some("1234567")).is_err());
        assert!(validate_gtin(Some("1234567890")).is_err());
        assert!(validate_gtin(Some("400638133393A")).is_err());
    }

    #[test]
    fn ncm_and_origin_code_validation() {
        assert_eq!(validate_ncm(None).unwrap(), None);
        assert_eq!(validate_ncm(Some("")).unwrap(), None);
        assert_eq!(validate_ncm(Some("84713012")).unwrap(), Some("84713012".into()));
        assert_eq!(
            validate_ncm(Some(" 8471.30.12 ")).unwrap(),
            Some("84713012".into())
        );
        assert!(validate_ncm(Some("8471301")).is_err());
        assert!(validate_ncm(Some("847130123")).is_err());
        assert!(validate_ncm(Some("8471301X")).is_err());

        assert_eq!(validate_origin_code(Some(" 0 ")).unwrap(), Some("0".into()));
        assert_eq!(validate_origin_code(Some("   ")).unwrap(), None);
        assert!(validate_origin_code(Some("12345678901234567")).is_err());
    }

    #[test]
    fn customer_document_normalization_is_country_agnostic() {
        assert_eq!(account::normalize_document(None).unwrap(), None);
        assert_eq!(account::normalize_document(Some("  .-/ ")).unwrap(), None);
        assert_eq!(
            account::normalize_document(Some("123.456.789-00")).unwrap(),
            Some("12345678900".into())
        );
        assert_eq!(
            account::normalize_document(Some("12.345.678/0001-99")).unwrap(),
            Some("12345678000199".into())
        );
        assert_eq!(
            account::normalize_document(Some("de 123-456-789")).unwrap(),
            Some("DE123456789".into())
        );
        assert!(account::normalize_document(Some("invalid@doc")).is_err());
    }

    #[test]
    fn update_inputs_distinguish_omitted_vs_explicit_null() {
        let omitted: UpdateProductInput = serde_json::from_value(json!({ "title": "A" })).unwrap();
        assert_eq!(omitted.manufacturer_id, None);

        let cleared: UpdateProductInput =
            serde_json::from_value(json!({ "manufacturer_id": null })).unwrap();
        assert_eq!(cleared.manufacturer_id, Some(None));

        let mid = Uuid::new_v4();
        let set: UpdateProductInput =
            serde_json::from_value(json!({ "manufacturer_id": mid })).unwrap();
        assert_eq!(set.manufacturer_id, Some(Some(mid)));

        let v_omitted: UpdateVariantInput = serde_json::from_value(json!({})).unwrap();
        assert_eq!(v_omitted.cost_cents, None);

        let v_cleared: UpdateVariantInput =
            serde_json::from_value(json!({ "cost_cents": null })).unwrap();
        assert_eq!(v_cleared.cost_cents, Some(None));

        let v_set: UpdateVariantInput =
            serde_json::from_value(json!({ "cost_cents": 2500 })).unwrap();
        assert_eq!(v_set.cost_cents, Some(Some(2500)));
    }

    #[test]
    fn storefront_responses_never_leak_cost_cents_or_external_id() {
        let now = Utc::now().fixed_offset();
        let mfg_id = Uuid::new_v4();
        let prod_id = Uuid::new_v4();
        let var_id = Uuid::new_v4();
        let order_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        let mfg = mfg_model::Model {
            id: mfg_id,
            name: "Acme".to_string(),
            slug: "acme".to_string(),
            logo_url: Some("/media/acme.png".to_string()),
            website: Some("https://acme.example".to_string()),
            external_id: Some("ERP-MFG-SECRET".to_string()),
            created_at: now,
            updated_at: now,
        };

        let product = ProductDetail {
            id: prod_id,
            title: "Widget".to_string(),
            slug: "widget".to_string(),
            description: Some("Desc".to_string()),
            brand: Some("Acme".to_string()),
            manufacturer_id: Some(mfg_id),
            manufacturer: Some(mfg.clone()),
            ncm: Some("84713012".to_string()),
            origin_code: Some("0".to_string()),
            external_id: Some("ERP-PROD-SECRET".to_string()),
            seo_title: None,
            seo_description: None,
            status: "active".to_string(),
            product_type: "physical".to_string(),
            affiliate_url: None,
            subscription_only: false,
            price_on_request: false,
            license_mode: "none".to_string(),
            metadata: json!({}),
            collection_ids: vec![],
            collections: vec![],
            tags: vec![],
            variants: vec![VariantDto {
                id: var_id,
                product_id: prod_id,
                sku: "WDG-1".to_string(),
                title: "Default".to_string(),
                price_cents: 9990,
                compare_at_price_cents: None,
                cost_cents: Some(4321),
                gtin: Some("4006381333931".to_string()),
                external_id: Some("ERP-VAR-SECRET".to_string()),
                stock_quantity: 10,
                reserved_quantity: 0,
                available_stock: 10,
                weight_grams: 100,
                length_cm: 10,
                width_cm: 10,
                height_cm: 10,
                image_url: None,
                attributes: json!({}),
                created_at: now,
                updated_at: now,
            }],
            images: vec![],
            created_at: now,
            updated_at: now,
        };

        let order = OrderDetail {
            id: order_id,
            order_number: "OX-20261203-ABCDEF".to_string(),
            external_id: Some("ERP-ORD-SECRET".to_string()),
            customer_id: Some(user_id),
            customer_name: Some("Alice".to_string()),
            customer_email: Some("alice@example.com".to_string()),
            status: "paid".to_string(),
            subtotal_cents: 9990,
            shipping_cents: 0,
            discount_cents: 0,
            discount_code: None,
            total_cents: 9990,
            installments: 1,
            installment_fee_cents: 0,
            shipping_address: json!({}),
            payment_plugin_id: Some("pix-mock".to_string()),
            payment_external_id: Some("pix_tx_1".to_string()),
            payment_payload: json!({}),
            reservation_expires_at: None,
            license_keys: vec![],
            items: vec![order_items::Model {
                id: Uuid::new_v4(),
                order_id,
                variant_id: var_id,
                sku_snapshot: "WDG-1".to_string(),
                title_snapshot: "Widget - Default".to_string(),
                quantity: 1,
                unit_price_cents: 9990,
                unit_cost_cents: Some(4321),
                created_at: now,
            }],
            invoice: None,
            awaiting_reply: false,
            unread_from_staff: 0,
            created_at: now,
            updated_at: now,
        };

        let user = users::Model {
            id: user_id,
            email: "alice@example.com".to_string(),
            password_hash: "hashed".to_string(),
            name: "Alice".to_string(),
            document: Some("12345678900".to_string()),
            phone: Some("+5511999999999".to_string()),
            external_id: Some("ERP-CUST-SECRET".to_string()),
            role: "customer".to_string(),
            is_active: true,
            token_version: 0,
            created_at: now,
            updated_at: now,
        };

        let cart = CartView {
            id: Uuid::new_v4(),
            customer_id: Some(user_id),
            currency: "BRL".to_string(),
            expires_at: None,
            items: vec![CartItemView {
                id: Uuid::new_v4(),
                variant_id: var_id,
                product_id: prod_id,
                product_title: "Widget".to_string(),
                product_slug: "widget".to_string(),
                sku: "WDG-1".to_string(),
                variant_title: "Default".to_string(),
                quantity: 1,
                unit_price_cents: 9990,
                line_total_cents: 9990,
                available_stock: 10,
                weight_grams: 100,
                image_url: None,
                is_digital: false,
                requires_shipping: true,
                is_affiliate: false,
            }],
            items_count: 1,
            subtotal_cents: 9990,
            discount_code: None,
            discount_cents: 0,
            discount_first_order_only: false,
            discount_max_uses_per_customer: None,
            total_cents: 9990,
            created_at: now,
            updated_at: now,
        };

        let sf_manufacturer = StorefrontManufacturer::from(mfg);
        let sf_product = StorefrontProductDetail::from(product.clone());
        let sf_products = PaginatedStorefrontProducts::from(PaginatedProducts {
            items: vec![product],
            page: 1,
            per_page: 20,
            total: 1,
        });
        let sf_order = StorefrontOrderDetail::from(order.clone());
        let sf_orders = PaginatedStorefrontOrders::from(PaginatedOrders {
            items: vec![order],
            page: 1,
            per_page: 20,
            total: 1,
        });
        let sf_user = users::PublicUser::from(user);

        let forbidden_keys = ["cost_cents", "unit_cost_cents", "external_id"];
        let forbidden_values = [
            "ERP-MFG-SECRET",
            "ERP-PROD-SECRET",
            "ERP-VAR-SECRET",
            "ERP-ORD-SECRET",
            "ERP-CUST-SECRET",
            "4321",
        ];

        for (label, payload) in [
            ("manufacturer", serde_json::to_value(&sf_manufacturer).unwrap()),
            ("product", serde_json::to_value(&sf_product).unwrap()),
            ("products", serde_json::to_value(&sf_products).unwrap()),
            ("order", serde_json::to_value(&sf_order).unwrap()),
            ("orders", serde_json::to_value(&sf_orders).unwrap()),
            ("user", serde_json::to_value(&sf_user).unwrap()),
            ("cart", serde_json::to_value(&cart).unwrap()),
        ] {
            assert_no_forbidden_keys(&payload, &forbidden_keys, label);
            let raw = serde_json::to_string(&payload).unwrap();
            for secret in forbidden_values {
                assert!(
                    !raw.contains(secret),
                    "secret '{secret}' leaked into storefront {label}: {raw}"
                );
            }
        }

        // Garante que campos públicos esperados continuam presentes no Storefront
        assert_eq!(sf_product.brand.as_deref(), Some("Acme"));
        assert_eq!(sf_product.manufacturer.as_ref().unwrap().slug, "acme");
        assert_eq!(sf_product.variants[0].gtin.as_deref(), Some("4006381333931"));
        assert_eq!(sf_user.document.as_deref(), Some("12345678900"));
        assert_eq!(sf_user.phone.as_deref(), Some("+5511999999999"));
    }
}
