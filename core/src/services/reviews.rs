//! Product reviews. Only a signed-in customer who bought the product can review it, with a rating
//! from 1 to 5, a text and up to three photos. Nothing shows in the store until the owner approves
//! it. The whole feature is off until the store setting `reviews_enabled` is turned on.

use std::collections::{BTreeMap, HashMap};

use axum::http::StatusCode;
use chrono::Utc;
use loco_rs::{controller::ErrorDetail, prelude::*};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseBackend, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, Statement, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::{
        product_reviews as reviews, products, review_images as images, store_settings, users,
    },
    plugins::manager,
    services::{
        audit::{self, AuditActor},
        rate_limit,
    },
};

/// Order statuses that count as a purchase. Pending, canceled, expired and returned do not.
/// A physical product also has to be `delivered`; a digital one counts as soon as it is paid.
pub const PURCHASE_STATUSES: [&str; 4] = ["paid", "processing", "shipped", "delivered"];
pub const STATUSES: [&str; 3] = ["pending", "approved", "rejected"];
pub const MAX_IMAGES: u64 = 3;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const BODY_MIN: usize = 10;
const BODY_MAX: usize = 2000;
const TITLE_MAX: usize = 120;
const REPLY_MAX: usize = 1000;

// ---------------------------------------------------------------------------------------------
// Shapes

#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    /// Mean rating with two decimals; null when there are no approved reviews.
    pub average: Option<f64>,
    pub count: i64,
    /// Approved reviews per star, keys `"1"` to `"5"`.
    pub histogram: BTreeMap<u8, i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicReview {
    pub id: Uuid,
    pub rating: i32,
    pub title: Option<String>,
    pub body: String,
    /// First name and the initial of the last one ("Maria S."). Never the e-mail or full name.
    pub author: String,
    pub images: Vec<String>,
    pub owner_reply: Option<String>,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicReviewPage {
    pub summary: Summary,
    pub items: Vec<PublicReview>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewImageView {
    pub id: Uuid,
    pub url: String,
    pub position: i32,
}

/// A review as its own author (and the owner) sees it.
#[derive(Clone, Debug, Serialize)]
pub struct OwnReview {
    pub id: Uuid,
    pub product_id: Uuid,
    pub rating: i32,
    pub title: Option<String>,
    pub body: String,
    pub status: String,
    pub owner_reply: Option<String>,
    pub images: Vec<ReviewImageView>,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Eligibility {
    /// The store setting is on.
    pub enabled: bool,
    /// The customer may write a new review of this product now.
    pub eligible: bool,
    /// `ok`, `disabled`, `not_purchased` or `already_reviewed`.
    pub reason: &'static str,
    /// The customer's own review of the product, when there is one.
    pub review: Option<OwnReview>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateReviewInput {
    /// 1 to 5.
    pub rating: i32,
    /// Optional, at most 120 characters.
    pub title: Option<String>,
    /// 10 to 2000 characters, plain text (no HTML).
    pub body: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateReviewInput {
    pub rating: Option<i32>,
    /// Empty string removes the title.
    pub title: Option<String>,
    pub body: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct PublicReviewsQuery {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ListReviewsFilter {
    /// `pending`, `approved` or `rejected`. Empty: all, pending first.
    pub status: Option<String>,
    pub product_id: Option<Uuid>,
    pub page: Option<u64>,
    pub per_page: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ModerateReviewInput {
    /// `approved` or `rejected`.
    pub status: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ReplyReviewInput {
    /// The store's public answer. Empty or missing removes it. At most 1000 characters.
    pub reply: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AdminReview {
    #[serde(flatten)]
    pub review: OwnReview,
    pub product_title: String,
    pub product_slug: String,
    pub customer_id: Uuid,
    pub customer_name: String,
    pub customer_email: String,
    pub order_id: Option<Uuid>,
    pub moderated_at: Option<chrono::DateTime<chrono::FixedOffset>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StatusCounts {
    pub pending: u64,
    pub approved: u64,
    pub rejected: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AdminReviewPage {
    pub enabled: bool,
    pub counts: StatusCounts,
    pub items: Vec<AdminReview>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

/// Where a stored photo lives, kept to delete the file after its row is gone.
#[derive(Clone, Debug)]
pub struct StoredFile {
    pub provider: String,
    pub key: String,
}

// ---------------------------------------------------------------------------------------------
// Rules without database

pub fn validate_rating(rating: i32) -> Result<i32> {
    if (1..=5).contains(&rating) {
        Ok(rating)
    } else {
        Err(Error::BadRequest("rating must be between 1 and 5".to_string()))
    }
}

/// Plain text only: control characters are dropped and anything that looks like an HTML tag is
/// refused, so the text is safe wherever a theme prints it.
pub fn clean_text(field: &str, raw: &str, min: usize, max: usize) -> Result<String> {
    let text: String = raw
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let text = text.trim().to_string();
    let chars: Vec<char> = text.chars().collect();
    let has_tag = chars
        .windows(2)
        .any(|w| w[0] == '<' && (w[1].is_ascii_alphabetic() || w[1] == '/' || w[1] == '!' || w[1] == '?'));
    if has_tag {
        return Err(Error::BadRequest(format!("{field} cannot contain HTML")));
    }
    let count = chars.len();
    if count < min {
        return Err(Error::BadRequest(if min <= 1 {
            format!("{field} is required")
        } else {
            format!("{field} must have at least {min} characters")
        }));
    }
    if count > max {
        return Err(Error::BadRequest(format!("{field} must have at most {max} characters")));
    }
    Ok(text)
}

/// Moderation moves a review to `approved` or `rejected`. Only the author sends it back to
/// `pending` (by editing), and a review already in that state is not moved again.
pub fn can_moderate(from: &str, to: &str) -> bool {
    matches!(to, "approved" | "rejected") && STATUSES.contains(&from) && from != to
}

/// "Maria Souza Lima" becomes "Maria L."; one word stays as it is.
pub fn public_author(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    match parts.as_slice() {
        [] => "Customer".to_string(),
        [only] => (*only).to_string(),
        [first, .., last] => {
            let initial = last.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            format!("{first} {initial}.")
        }
    }
}

/// The type of an image by its first bytes, not by the name the client sent: `(extension, mime)`.
pub fn sniff_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(("png", "image/png"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("gif", "image/gif"))
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

/// Removes the metadata a phone writes into a photo (location, camera, comments): the EXIF, XMP
/// and comment segments of a JPEG, and the text, EXIF and time chunks of a PNG. Other formats and
/// anything that does not parse cleanly are returned as they came.
pub fn strip_metadata(bytes: &[u8]) -> Vec<u8> {
    strip_jpeg(bytes)
        .or_else(|| strip_png(bytes))
        .unwrap_or_else(|| bytes.to_vec())
}

fn strip_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let mut out = vec![0xFF, 0xD8];
    let mut i = 2;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            return None;
        }
        let marker = bytes[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        // Start of scan: the rest is image data.
        if marker == 0xDA {
            out.extend_from_slice(&bytes[i..]);
            return Some(out);
        }
        let len = usize::from(u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]));
        if len < 2 || i + 2 + len > bytes.len() {
            return None;
        }
        // APP1 (EXIF, XMP), APP13 (Photoshop) and COM (comment).
        if !matches!(marker, 0xE1 | 0xED | 0xFE) {
            out.extend_from_slice(&bytes[i..i + 2 + len]);
        }
        i += 2 + len;
    }
    None
}

fn strip_png(bytes: &[u8]) -> Option<Vec<u8>> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if !bytes.starts_with(&SIGNATURE) {
        return None;
    }
    let mut out = SIGNATURE.to_vec();
    let mut i = 8;
    while i + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let end = i.checked_add(12)?.checked_add(len)?;
        if end > bytes.len() {
            return None;
        }
        let kind = &bytes[i + 4..i + 8];
        if !matches!(kind, b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"tIME") {
            out.extend_from_slice(&bytes[i..end]);
        }
        i = end;
        if kind == b"IEND" {
            return Some(out);
        }
    }
    None
}

fn conflict(message: &str) -> Error {
    Error::CustomError(StatusCode::CONFLICT, ErrorDetail::new("conflict", message))
}

fn forbidden(message: &str) -> Error {
    Error::CustomError(StatusCode::FORBIDDEN, ErrorDetail::new("forbidden", message))
}

// ---------------------------------------------------------------------------------------------
// Setting and lookups

pub async fn enabled(ctx: &AppContext) -> Result<bool> {
    Ok(store_settings::Entity::find_by_id("default".to_string())
        .one(&ctx.db)
        .await?
        .is_some_and(|s| s.reviews_enabled))
}

/// The product of a public page: active only, never a draft or an archived one.
async fn active_product(ctx: &AppContext, slug: &str) -> Result<products::Model> {
    products::Entity::find()
        .filter(products::Column::Slug.eq(slug))
        .filter(products::Column::Status.eq("active"))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)
}

/// The newest order of this customer with the product, received (physical) or paid (digital).
pub async fn qualifying_order(
    ctx: &AppContext,
    customer_id: Uuid,
    product_id: Uuid,
) -> Result<Option<Uuid>> {
    let row = ctx
        .db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT o.id AS id FROM orders o \
             JOIN order_items oi ON oi.order_id = o.id \
             JOIN product_variants v ON v.id = oi.variant_id \
             JOIN products p ON p.id = v.product_id \
             WHERE o.customer_id = $1 AND v.product_id = $2 \
               AND o.status IN ('paid', 'processing', 'shipped', 'delivered') \
               AND (o.status = 'delivered' OR p.product_type = 'digital') \
             ORDER BY o.created_at DESC LIMIT 1",
            [customer_id.into(), product_id.into()],
        ))
        .await?;
    row.map(|r| r.try_get::<Uuid>("", "id"))
        .transpose()
        .map_err(|e| Error::string(&e.to_string()))
}

fn empty_summary() -> Summary {
    Summary {
        average: None,
        count: 0,
        histogram: (1..=5).map(|star| (star, 0)).collect(),
    }
}

/// Approved-review summaries of several products in one query.
pub async fn summaries(ctx: &AppContext, product_ids: &[Uuid]) -> Result<HashMap<Uuid, Summary>> {
    if product_ids.is_empty() {
        return Ok(HashMap::new());
    }
    // Uuid values only (hex and dashes), so the list is safe to write into the statement.
    let list = product_ids
        .iter()
        .map(|id| format!("'{id}'"))
        .collect::<Vec<_>>()
        .join(",");
    let rows = ctx
        .db
        .query_all_raw(Statement::from_string(
            DatabaseBackend::Postgres,
            format!(
                "SELECT product_id, rating, COUNT(*)::bigint AS n FROM product_reviews \
                 WHERE status = 'approved' AND product_id IN ({list}) GROUP BY product_id, rating"
            ),
        ))
        .await?;
    let mut by_product: HashMap<Uuid, Summary> = HashMap::new();
    for row in rows {
        let product_id: Uuid = row.try_get("", "product_id").map_err(|e| Error::string(&e.to_string()))?;
        let rating: i32 = row.try_get("", "rating").map_err(|e| Error::string(&e.to_string()))?;
        let n: i64 = row.try_get("", "n").map_err(|e| Error::string(&e.to_string()))?;
        let entry = by_product.entry(product_id).or_insert_with(empty_summary);
        if let Ok(star) = u8::try_from(rating) {
            entry.histogram.insert(star, n);
        }
    }
    for summary in by_product.values_mut() {
        summary.count = summary.histogram.values().sum();
        let total: i64 = summary.histogram.iter().map(|(star, n)| i64::from(*star) * n).sum();
        summary.average = (summary.count > 0).then(|| average(total, summary.count));
    }
    Ok(by_product)
}

fn average(total: i64, count: i64) -> f64 {
    ((total as f64 / count as f64) * 100.0).round() / 100.0
}

/// Fills `avg_rating` and `review_count` of storefront products with one query, whatever the
/// number of products. With reviews off, every product shows no rating.
pub async fn attach_ratings(
    ctx: &AppContext,
    items: &mut [crate::services::catalog::StorefrontProductDetail],
) -> Result<()> {
    if items.is_empty() || !enabled(ctx).await? {
        return Ok(());
    }
    let ids: Vec<Uuid> = items.iter().map(|p| p.id).collect();
    let found = summaries(ctx, &ids).await?;
    for item in items {
        if let Some(summary) = found.get(&item.id) {
            item.avg_rating = summary.average;
            item.review_count = summary.count;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Views

async fn images_of(
    ctx: &impl ConnectionTrait,
    review_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<images::Model>>> {
    let mut map: HashMap<Uuid, Vec<images::Model>> = HashMap::new();
    if review_ids.is_empty() {
        return Ok(map);
    }
    for image in images::Entity::find()
        .filter(images::Column::ReviewId.is_in(review_ids.iter().copied()))
        .order_by_asc(images::Column::Position)
        .order_by_asc(images::Column::CreatedAt)
        .all(ctx)
        .await?
    {
        map.entry(image.review_id).or_default().push(image);
    }
    Ok(map)
}

fn own_view(review: reviews::Model, imgs: Vec<images::Model>) -> OwnReview {
    OwnReview {
        id: review.id,
        product_id: review.product_id,
        rating: review.rating,
        title: review.title,
        body: review.body,
        status: review.status,
        owner_reply: review.owner_reply,
        images: imgs
            .into_iter()
            .map(|i| ReviewImageView {
                id: i.id,
                url: i.url,
                position: i.position,
            })
            .collect(),
        created_at: review.created_at,
        updated_at: review.updated_at,
    }
}

async fn own_review_view(ctx: &AppContext, review: reviews::Model) -> Result<OwnReview> {
    let mut map = images_of(&ctx.db, &[review.id]).await?;
    let imgs = map.remove(&review.id).unwrap_or_default();
    Ok(own_view(review, imgs))
}

/// Public list for a product page: approved reviews only, newest first, with the summary.
pub async fn list_public(
    ctx: &AppContext,
    slug: &str,
    query: PublicReviewsQuery,
) -> Result<PublicReviewPage> {
    if !enabled(ctx).await? {
        return Err(Error::NotFound);
    }
    let product = active_product(ctx, slug).await?;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(10).clamp(1, 50);

    let summary = summaries(ctx, &[product.id])
        .await?
        .remove(&product.id)
        .unwrap_or_else(empty_summary);

    let paginator = reviews::Entity::find()
        .filter(reviews::Column::ProductId.eq(product.id))
        .filter(reviews::Column::Status.eq("approved"))
        .order_by_desc(reviews::Column::CreatedAt)
        .paginate(&ctx.db, per_page);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;

    let authors: HashMap<Uuid, String> = users::Entity::find()
        .filter(users::Column::Id.is_in(rows.iter().map(|r| r.customer_id)))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|u| (u.id, public_author(&u.name)))
        .collect();
    let mut imgs = images_of(&ctx.db, &rows.iter().map(|r| r.id).collect::<Vec<_>>()).await?;

    let items = rows
        .into_iter()
        .map(|r| PublicReview {
            author: authors.get(&r.customer_id).cloned().unwrap_or_else(|| "Customer".to_string()),
            images: imgs.remove(&r.id).unwrap_or_default().into_iter().map(|i| i.url).collect(),
            id: r.id,
            rating: r.rating,
            title: r.title,
            body: r.body,
            owner_reply: r.owner_reply,
            created_at: r.created_at,
        })
        .collect();

    Ok(PublicReviewPage {
        summary,
        items,
        page,
        per_page,
        total,
    })
}

async fn own_for_product(
    ctx: &AppContext,
    customer_id: Uuid,
    product_id: Uuid,
) -> Result<Option<reviews::Model>> {
    Ok(reviews::Entity::find()
        .filter(reviews::Column::CustomerId.eq(customer_id))
        .filter(reviews::Column::ProductId.eq(product_id))
        .one(&ctx.db)
        .await?)
}

/// May this customer write a review of this product? The answer is for the interface; the same
/// rules run again on every write.
pub async fn eligibility(ctx: &AppContext, customer_id: Uuid, slug: &str) -> Result<Eligibility> {
    let product = active_product(ctx, slug).await?;
    if !enabled(ctx).await? {
        return Ok(Eligibility {
            enabled: false,
            eligible: false,
            reason: "disabled",
            review: None,
        });
    }
    if let Some(existing) = own_for_product(ctx, customer_id, product.id).await? {
        return Ok(Eligibility {
            enabled: true,
            eligible: false,
            reason: "already_reviewed",
            review: Some(own_review_view(ctx, existing).await?),
        });
    }
    let bought = qualifying_order(ctx, customer_id, product.id).await?.is_some();
    Ok(Eligibility {
        enabled: true,
        eligible: bought,
        reason: if bought { "ok" } else { "not_purchased" },
        review: None,
    })
}

// ---------------------------------------------------------------------------------------------
// Customer writes

pub async fn create(
    ctx: &AppContext,
    customer_id: Uuid,
    slug: &str,
    input: CreateReviewInput,
) -> Result<OwnReview> {
    if !enabled(ctx).await? {
        return Err(Error::NotFound);
    }
    let product = active_product(ctx, slug).await?;
    rate_limit::check_customer(rate_limit::REVIEW_WRITE_CUSTOMER, customer_id)?;
    let rating = validate_rating(input.rating)?;
    let title = match input.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Some(clean_text("title", t, 1, TITLE_MAX)?),
        None => None,
    };
    let body = clean_text("body", &input.body, BODY_MIN, BODY_MAX)?;

    let order_id = qualifying_order(ctx, customer_id, product.id)
        .await?
        .ok_or_else(|| forbidden("only customers who received this product can review it"))?;
    if own_for_product(ctx, customer_id, product.id).await?.is_some() {
        return Err(conflict("you already reviewed this product; edit your review instead"));
    }

    let now = Utc::now().fixed_offset();
    let inserted = reviews::ActiveModel {
        id: Set(Uuid::new_v4()),
        product_id: Set(product.id),
        customer_id: Set(customer_id),
        order_id: Set(Some(order_id)),
        rating: Set(rating),
        title: Set(title),
        body: Set(body),
        status: Set("pending".to_string()),
        owner_reply: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        moderated_at: Set(None),
    }
    .insert(&ctx.db)
    .await;
    match inserted {
        Ok(model) => own_review_view(ctx, model).await,
        // Two requests at once: the unique key lets only one through.
        Err(err) => {
            if own_for_product(ctx, customer_id, product.id).await?.is_some() {
                Err(conflict("you already reviewed this product; edit your review instead"))
            } else {
                Err(err.into())
            }
        }
    }
}

async fn find_own(ctx: &AppContext, customer_id: Uuid, id: Uuid) -> Result<reviews::Model> {
    // Someone else's review looks the same as one that does not exist.
    reviews::Entity::find_by_id(id)
        .filter(reviews::Column::CustomerId.eq(customer_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)
}

/// An edit sends the review back to the owner for approval.
pub async fn update_own(
    ctx: &AppContext,
    customer_id: Uuid,
    id: Uuid,
    input: UpdateReviewInput,
) -> Result<OwnReview> {
    if !enabled(ctx).await? {
        return Err(Error::NotFound);
    }
    let existing = find_own(ctx, customer_id, id).await?;
    rate_limit::check_customer(rate_limit::REVIEW_WRITE_CUSTOMER, customer_id)?;
    let mut active: reviews::ActiveModel = existing.into();
    if let Some(rating) = input.rating {
        active.rating = Set(validate_rating(rating)?);
    }
    if let Some(title) = input.title {
        let title = title.trim();
        active.title = Set(if title.is_empty() {
            None
        } else {
            Some(clean_text("title", title, 1, TITLE_MAX)?)
        });
    }
    if let Some(body) = input.body {
        active.body = Set(clean_text("body", &body, BODY_MIN, BODY_MAX)?);
    }
    active.status = Set("pending".to_string());
    active.updated_at = Set(Utc::now().fixed_offset());
    let model = active.update(&ctx.db).await?;
    own_review_view(ctx, model).await
}

/// Customers can always remove their own review, even with the feature off.
pub async fn delete_own(ctx: &AppContext, customer_id: Uuid, id: Uuid) -> Result<()> {
    let existing = find_own(ctx, customer_id, id).await?;
    remove_review(ctx, existing.id).await
}

async fn remove_review(ctx: &AppContext, id: Uuid) -> Result<()> {
    let txn = ctx.db.begin().await?;
    let files = images::Entity::find()
        .filter(images::Column::ReviewId.eq(id))
        .all(&txn)
        .await?
        .into_iter()
        .map(|i| StoredFile {
            provider: i.storage_provider,
            key: i.storage_key,
        })
        .collect::<Vec<_>>();
    reviews::Entity::delete_by_id(id).exec(&txn).await?;
    txn.commit().await?;
    delete_files(ctx, files).await;
    Ok(())
}

/// Adds a photo to the customer's own review. The type comes from the bytes, the size is capped,
/// metadata is removed, and a review has at most three photos. The review goes back to pending.
pub async fn add_image(
    ctx: &AppContext,
    customer_id: Uuid,
    review_id: Uuid,
    bytes: Vec<u8>,
) -> Result<OwnReview> {
    if !enabled(ctx).await? {
        return Err(Error::NotFound);
    }
    find_own(ctx, customer_id, review_id).await?;
    rate_limit::check_customer(rate_limit::REVIEW_IMAGE_CUSTOMER, customer_id)?;
    if bytes.is_empty() {
        return Err(Error::BadRequest("file is empty".to_string()));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(Error::BadRequest(format!(
            "image is larger than {} MB",
            MAX_IMAGE_BYTES / (1024 * 1024)
        )));
    }
    let (ext, mime) = sniff_image(&bytes)
        .ok_or_else(|| Error::BadRequest("only JPEG, PNG, WebP and GIF images are accepted".to_string()))?;
    let clean = strip_metadata(&bytes);

    // The review row is locked, so two uploads at once cannot go past the limit.
    let txn = ctx.db.begin().await?;
    let review = reviews::Entity::find_by_id(review_id)
        .filter(reviews::Column::CustomerId.eq(customer_id))
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    let current = images::Entity::find()
        .filter(images::Column::ReviewId.eq(review_id))
        .count(&txn)
        .await?;
    if current >= MAX_IMAGES {
        return Err(Error::BadRequest(format!("a review can have at most {MAX_IMAGES} photos")));
    }

    let id = Uuid::new_v4();
    let key = format!("reviews/{review_id}/{id}.{ext}");
    let (provider, provider_slug, config) = manager::resolve_active_storage_provider(ctx).await?;
    let stored = provider.upload(key, mime.to_string(), clean, config).await?;
    let saved = async {
        images::ActiveModel {
            id: Set(id),
            review_id: Set(review_id),
            storage_provider: Set(provider_slug.clone()),
            storage_key: Set(stored.key.clone()),
            url: Set(stored.url.clone()),
            position: Set(current as i32),
            created_at: Set(Utc::now().fixed_offset()),
        }
        .insert(&txn)
        .await?;
        let mut active: reviews::ActiveModel = review.into();
        active.status = Set("pending".to_string());
        active.updated_at = Set(Utc::now().fixed_offset());
        active.update(&txn).await
    }
    .await;
    match saved {
        Ok(model) => {
            txn.commit().await?;
            own_review_view(ctx, model).await
        }
        Err(err) => {
            drop(txn);
            delete_files(
                ctx,
                vec![StoredFile {
                    provider: provider_slug,
                    key: stored.key,
                }],
            )
            .await;
            Err(err.into())
        }
    }
}

pub async fn delete_image(
    ctx: &AppContext,
    customer_id: Uuid,
    review_id: Uuid,
    image_id: Uuid,
) -> Result<OwnReview> {
    let review = find_own(ctx, customer_id, review_id).await?;
    let image = images::Entity::find_by_id(image_id)
        .filter(images::Column::ReviewId.eq(review_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    images::Entity::delete_by_id(image.id).exec(&ctx.db).await?;
    delete_files(
        ctx,
        vec![StoredFile {
            provider: image.storage_provider,
            key: image.storage_key,
        }],
    )
    .await;
    own_review_view(ctx, review).await
}

/// Deletes stored photo files. A file that is already gone is not an error.
pub async fn delete_files(ctx: &AppContext, files: Vec<StoredFile>) {
    for file in files {
        match manager::resolve_storage_provider_by_slug(ctx, &file.provider).await {
            Ok((provider, config)) => {
                let _ = provider.delete(file.key, config).await;
            }
            Err(err) => tracing::warn!(provider = %file.provider, error = %err, "review photo file left behind"),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Privacy

/// Removes every review of a customer inside the erasure transaction. Returns the photo files,
/// which the caller deletes after the commit.
pub async fn erase_for_customer<C: ConnectionTrait>(
    db: &C,
    customer_id: Uuid,
) -> Result<Vec<StoredFile>> {
    let ids: Vec<Uuid> = reviews::Entity::find()
        .filter(reviews::Column::CustomerId.eq(customer_id))
        .all(db)
        .await?
        .into_iter()
        .map(|r| r.id)
        .collect();
    let files = images::Entity::find()
        .filter(images::Column::ReviewId.is_in(ids.clone()))
        .all(db)
        .await?
        .into_iter()
        .map(|i| StoredFile {
            provider: i.storage_provider,
            key: i.storage_key,
        })
        .collect();
    reviews::Entity::delete_many()
        .filter(reviews::Column::Id.is_in(ids))
        .exec(db)
        .await?;
    Ok(files)
}

/// The customer's reviews for the data export.
pub async fn export_for_customer(ctx: &AppContext, customer_id: Uuid) -> Result<Vec<Value>> {
    let rows = reviews::Entity::find()
        .filter(reviews::Column::CustomerId.eq(customer_id))
        .order_by_asc(reviews::Column::CreatedAt)
        .all(&ctx.db)
        .await?;
    let mut imgs = images_of(&ctx.db, &rows.iter().map(|r| r.id).collect::<Vec<_>>()).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "product_id": r.product_id,
                "rating": r.rating,
                "title": r.title,
                "body": r.body,
                "status": r.status,
                "images": imgs.remove(&r.id).unwrap_or_default().into_iter().map(|i| i.url).collect::<Vec<_>>(),
                "created_at": r.created_at,
            })
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Admin

async fn counts(ctx: &AppContext) -> Result<StatusCounts> {
    let count = |status: &'static str| async move {
        reviews::Entity::find()
            .filter(reviews::Column::Status.eq(status))
            .count(&ctx.db)
            .await
    };
    Ok(StatusCounts {
        pending: count("pending").await?,
        approved: count("approved").await?,
        rejected: count("rejected").await?,
    })
}

async fn admin_views(ctx: &AppContext, rows: Vec<reviews::Model>) -> Result<Vec<AdminReview>> {
    let product_ids: Vec<Uuid> = rows.iter().map(|r| r.product_id).collect();
    let customer_ids: Vec<Uuid> = rows.iter().map(|r| r.customer_id).collect();
    let products: HashMap<Uuid, products::Model> = products::Entity::find()
        .filter(products::Column::Id.is_in(product_ids))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let customers: HashMap<Uuid, users::Model> = users::Entity::find()
        .filter(users::Column::Id.is_in(customer_ids))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|u| (u.id, u))
        .collect();
    let mut imgs = images_of(&ctx.db, &rows.iter().map(|r| r.id).collect::<Vec<_>>()).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let product = products.get(&r.product_id);
            let customer = customers.get(&r.customer_id);
            let (customer_id, order_id, moderated_at) = (r.customer_id, r.order_id, r.moderated_at);
            let list = imgs.remove(&r.id).unwrap_or_default();
            AdminReview {
                product_title: product.map(|p| p.title.clone()).unwrap_or_default(),
                product_slug: product.map(|p| p.slug.clone()).unwrap_or_default(),
                customer_id,
                customer_name: customer.map(|c| c.name.clone()).unwrap_or_default(),
                customer_email: customer.map(|c| c.email.clone()).unwrap_or_default(),
                order_id,
                moderated_at,
                review: own_view(r, list),
            }
        })
        .collect())
}

pub async fn list_admin(ctx: &AppContext, filter: ListReviewsFilter) -> Result<AdminReviewPage> {
    let page = filter.page.unwrap_or(1).max(1);
    let per_page = filter.per_page.unwrap_or(20).clamp(1, 100);
    let mut query = reviews::Entity::find();
    if let Some(status) = filter.status.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !STATUSES.contains(&status) {
            return Err(Error::BadRequest(
                "status must be one of: pending, approved, rejected".to_string(),
            ));
        }
        query = query.filter(reviews::Column::Status.eq(status));
    }
    if let Some(product_id) = filter.product_id {
        query = query.filter(reviews::Column::ProductId.eq(product_id));
    }
    // Pending first, the oldest waiting at the top; then the rest, newest first.
    let paginator = query
        .order_by_desc(sea_orm::sea_query::Expr::cust("(status = 'pending')"))
        .order_by_asc(sea_orm::sea_query::Expr::cust(
            "CASE WHEN status = 'pending' THEN created_at END",
        ))
        .order_by_desc(reviews::Column::CreatedAt)
        .paginate(&ctx.db, per_page);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    Ok(AdminReviewPage {
        enabled: enabled(ctx).await?,
        counts: counts(ctx).await?,
        items: admin_views(ctx, rows).await?,
        page,
        per_page,
        total,
    })
}

async fn find_any(ctx: &AppContext, id: Uuid) -> Result<reviews::Model> {
    reviews::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)
}

pub async fn get_admin(ctx: &AppContext, id: Uuid) -> Result<AdminReview> {
    let row = find_any(ctx, id).await?;
    admin_views(ctx, vec![row])
        .await?
        .pop()
        .ok_or_else(|| Error::NotFound)
}

pub async fn moderate(
    ctx: &AppContext,
    id: Uuid,
    input: ModerateReviewInput,
    actor: &AuditActor,
) -> Result<AdminReview> {
    let to = input.status.trim().to_ascii_lowercase();
    let txn = ctx.db.begin().await?;
    let existing = reviews::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if !can_moderate(&existing.status, &to) {
        return Err(Error::BadRequest(format!(
            "a {} review cannot be set to '{to}' (use 'approved' or 'rejected')",
            existing.status
        )));
    }
    let before = existing.status.clone();
    let mut active: reviews::ActiveModel = existing.into();
    active.status = Set(to.clone());
    active.moderated_at = Set(Some(Utc::now().fixed_offset()));
    active.update(&txn).await?;
    audit::record(
        &txn,
        actor,
        "review.moderate",
        "review",
        id.to_string(),
        json!({ "status": { "before": before, "after": to } }),
    )
    .await?;
    txn.commit().await?;
    get_admin(ctx, id).await
}

pub async fn reply(
    ctx: &AppContext,
    id: Uuid,
    input: ReplyReviewInput,
    actor: &AuditActor,
) -> Result<AdminReview> {
    let existing = find_any(ctx, id).await?;
    let text = match input.reply.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Some(clean_text("reply", t, 1, REPLY_MAX)?),
        None => None,
    };
    let had_reply = existing.owner_reply.is_some();
    let mut active: reviews::ActiveModel = existing.into();
    active.owner_reply = Set(text.clone());
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        actor,
        "review.reply",
        "review",
        id.to_string(),
        json!({ "owner_reply": { "before": had_reply, "after": text.is_some() } }),
    )
    .await?;
    get_admin(ctx, id).await
}

pub async fn delete_admin(ctx: &AppContext, id: Uuid, actor: &AuditActor) -> Result<()> {
    let existing = find_any(ctx, id).await?;
    remove_review(ctx, id).await?;
    audit::record(
        &ctx.db,
        actor,
        "review.delete",
        "review",
        id.to_string(),
        json!({ "product_id": existing.product_id, "status": existing.status }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_must_be_from_1_to_5() {
        for ok in 1..=5 {
            assert_eq!(validate_rating(ok).unwrap(), ok);
        }
        for bad in [-1, 0, 6, 100, i32::MIN, i32::MAX] {
            assert!(validate_rating(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn purchases_that_count() {
        for status in ["paid", "processing", "shipped", "delivered"] {
            assert!(PURCHASE_STATUSES.contains(&status));
        }
        for status in ["pending_payment", "canceled", "expired", "refunded", "returned"] {
            assert!(!PURCHASE_STATUSES.contains(&status), "{status}");
        }
    }

    #[test]
    fn only_approve_or_reject_and_never_to_the_same_status() {
        assert!(can_moderate("pending", "approved"));
        assert!(can_moderate("pending", "rejected"));
        assert!(can_moderate("approved", "rejected"));
        assert!(can_moderate("rejected", "approved"));
        assert!(!can_moderate("approved", "approved"));
        assert!(!can_moderate("approved", "pending"));
        assert!(!can_moderate("rejected", "pending"));
        assert!(!can_moderate("pending", "pending"));
        assert!(!can_moderate("pending", "deleted"));
        assert!(!can_moderate("bogus", "approved"));
    }

    #[test]
    fn text_is_plain_and_has_limits() {
        assert_eq!(clean_text("body", "  Great product, works well.  ", 10, 2000).unwrap(), "Great product, works well.");
        assert!(clean_text("body", "short", 10, 2000).is_err());
        assert!(clean_text("body", &"a".repeat(2001), 10, 2000).is_err());
        assert!(clean_text("body", &"a".repeat(2000), 10, 2000).is_ok());
        assert!(clean_text("body", "nice <script>alert(1)</script> thing", 10, 2000).is_err());
        assert!(clean_text("body", "nice <b>bold</b> thing here", 10, 2000).is_err());
        assert!(clean_text("body", "<!-- hidden --> comment text", 10, 2000).is_err());
        // A comparison is not a tag.
        assert!(clean_text("body", "price < 10 and quality > expected", 10, 2000).is_ok());
        // Control characters are dropped, line breaks kept.
        assert_eq!(clean_text("body", "line one\u{0}\nline two", 10, 2000).unwrap(), "line one\nline two");
    }

    #[test]
    fn public_author_hides_the_full_name() {
        assert_eq!(public_author("Maria Souza Lima"), "Maria L.");
        assert_eq!(public_author("joão silva"), "joão S.");
        assert_eq!(public_author("Madonna"), "Madonna");
        assert_eq!(public_author("   "), "Customer");
    }

    #[test]
    fn image_type_comes_from_the_bytes() {
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]).map(|t| t.0), Some("jpg"));
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nrest").map(|t| t.0), Some("png"));
        assert_eq!(sniff_image(b"GIF89a....").map(|t| t.0), Some("gif"));
        assert_eq!(sniff_image(b"RIFF\x00\x00\x00\x00WEBPVP8 ").map(|t| t.0), Some("webp"));
        assert!(sniff_image(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_none());
        assert!(sniff_image(b"<?php echo 1;").is_none());
        assert!(sniff_image(b"%PDF-1.7").is_none());
        assert!(sniff_image(b"").is_none());
    }

    #[test]
    fn jpeg_exif_is_removed_and_the_picture_kept() {
        let mut jpeg = vec![0xFF, 0xD8];
        // APP0 (kept), APP1 EXIF (dropped), COM (dropped), SOS and data.
        jpeg.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46]);
        jpeg.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x08, b'E', b'x', b'i', b'f', 0x47, 0x50]);
        jpeg.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x04, b'h', b'i']);
        jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, 0xFF, 0xD9]);
        let out = strip_metadata(&jpeg);
        assert!(!out.windows(4).any(|w| w == b"Exif"));
        assert!(out.starts_with(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(out.ends_with(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, 0xFF, 0xD9]));
        assert!(out.len() < jpeg.len());
    }

    #[test]
    fn png_text_chunks_are_removed() {
        let chunk = |kind: &[u8; 4], data: &[u8]| {
            let mut c = (data.len() as u32).to_be_bytes().to_vec();
            c.extend_from_slice(kind);
            c.extend_from_slice(data);
            c.extend_from_slice(&[0, 0, 0, 0]);
            c
        };
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend(chunk(b"IHDR", &[0; 13]));
        png.extend(chunk(b"tEXt", b"GPS=secret"));
        png.extend(chunk(b"eXIf", b"camera"));
        png.extend(chunk(b"IDAT", &[1, 2, 3]));
        png.extend(chunk(b"IEND", &[]));
        let out = strip_metadata(&png);
        assert!(!out.windows(3).any(|w| w == b"GPS"));
        assert!(out.windows(4).any(|w| w == b"IDAT"));
        assert!(out.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn broken_or_other_images_pass_through_unchanged() {
        let gif = b"GIF89a-not-touched".to_vec();
        assert_eq!(strip_metadata(&gif), gif);
        let broken = vec![0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF];
        assert_eq!(strip_metadata(&broken), broken);
    }

    #[test]
    fn average_has_two_decimals() {
        assert_eq!(average(14, 3), 4.67);
        assert_eq!(average(10, 2), 5.0);
        assert_eq!(empty_summary().count, 0);
        assert_eq!(empty_summary().histogram.len(), 5);
    }
}
