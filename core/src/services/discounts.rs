use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    sea_query::Expr,
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::{
    models::{collection_products, collections, coupon_scopes, discounts, orders, product_tags, products},
    services::{
        audit::{self, AuditActor},
        catalog::{legacy_slugify, slugify},
    },
};

const ALLOWED_TYPES: [&str; 3] = ["percentage", "fixed_amount", "free_shipping"];
const SCOPE_KINDS: [&str; 3] = ["product", "tag", "collection"];
const MAX_SCOPE_ENTRIES: usize = 100;

/// Message when a scoped coupon matches nothing in the bag.
pub const NO_MATCH_MESSAGE: &str = "this coupon does not apply to the items in your bag";
/// Message when a first-purchase coupon meets a customer who already bought. Themes may match it
/// to show their own text.
pub const FIRST_ORDER_MESSAGE: &str = "this coupon is only for a first purchase";
/// Message when the customer already used the coupon as many times as allowed.
pub const ALREADY_USED_MESSAGE: &str = "you already used this coupon";
/// Message when the coupon needs to know the buyer and the order has no e-mail.
pub const EMAIL_NEEDED_MESSAGE: &str = "enter your e-mail to use this coupon";

/// Orders that count as a purchase: paid, or later in the life of an order.
const PURCHASE_STATUSES: [&str; 5] = ["paid", "processing", "shipped", "delivered", "returned"];

/// One thing a coupon is limited to. `target` is a product id, a collection id
/// or a tag slug, by `kind` (`product`, `collection`, `tag`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
pub struct CouponScope {
    pub kind: String,
    pub target: String,
}

/// A scope entry as shown to the owner, with a readable name.
#[derive(Clone, Debug, Serialize)]
pub struct CouponScopeView {
    pub kind: String,
    pub target: String,
    pub label: String,
}

/// A coupon with the things it is limited to (empty: the whole store).
#[derive(Clone, Debug, Serialize)]
pub struct DiscountView {
    #[serde(flatten)]
    pub discount: discounts::Model,
    pub scope: Vec<CouponScopeView>,
}

/// A cart line as the coupon rules see it.
#[derive(Clone, Debug)]
pub struct DiscountLine {
    pub product_id: Uuid,
    pub line_total_cents: i64,
    pub tags: HashSet<String>,
    pub collection_ids: HashSet<Uuid>,
    /// False for price-on-request and subscription-only products.
    pub discountable: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateDiscountInput {
    pub code: String,
    pub name: String,
    pub discount_type: String,
    pub value: i64,
    pub min_order_cents: Option<i64>,
    pub max_uses: Option<i32>,
    pub starts_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub ends_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub is_active: Option<bool>,
    /// Only for a customer with no earlier paid order. Default false.
    pub first_order_only: Option<bool>,
    /// How many orders of one customer may use the coupon (at least 1). Null or omitted: no limit.
    pub max_uses_per_customer: Option<i32>,
    /// Limits the coupon to products, tags or collections. Empty or missing: the whole store.
    pub scope: Option<Vec<CouponScope>>,
}

/// Full update (PUT): null `max_uses`, `max_uses_per_customer`, `starts_at` and `ends_at` clear the
/// field, and an omitted `first_order_only` is false.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateDiscountInput {
    pub code: String,
    pub name: String,
    pub discount_type: String,
    pub value: i64,
    pub min_order_cents: Option<i64>,
    pub max_uses: Option<i32>,
    pub starts_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub ends_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub is_active: Option<bool>,
    /// Only for a customer with no earlier paid order. Default false.
    pub first_order_only: Option<bool>,
    /// How many orders of one customer may use the coupon (at least 1). Null or omitted: no limit.
    pub max_uses_per_customer: Option<i32>,
    /// Limits the coupon to products, tags or collections. Empty or missing: the whole store.
    pub scope: Option<Vec<CouponScope>>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ToggleDiscountInput {
    pub is_active: bool,
}

pub fn normalize_code(raw: &str) -> String {
    raw.trim().to_uppercase()
}

fn scope_matches(scope: &[CouponScope], line: &DiscountLine) -> bool {
    scope.iter().any(|rule| match rule.kind.as_str() {
        "product" => Uuid::parse_str(&rule.target).is_ok_and(|id| id == line.product_id),
        "tag" => line.tags.contains(&rule.target),
        "collection" => {
            Uuid::parse_str(&rule.target).is_ok_and(|id| line.collection_ids.contains(&id))
        }
        _ => false,
    })
}

/// Sum of the lines the coupon can discount: every discountable line for a
/// whole-store coupon, only the matching ones for a scoped coupon.
pub fn eligible_subtotal(scope: &[CouponScope], lines: &[DiscountLine]) -> i64 {
    lines
        .iter()
        .filter(|l| l.discountable && (scope.is_empty() || scope_matches(scope, l)))
        .map(|l| l.line_total_cents)
        .sum()
}

/// Like [`evaluate_discount`] for a scoped coupon. The minimum order and the
/// percentage or fixed amount apply to the matching lines only. Fails when no
/// line matches.
pub fn evaluate_scoped(
    discount: &discounts::Model,
    scope: &[CouponScope],
    lines: &[DiscountLine],
    shipping_cents: i64,
) -> Result<i64> {
    let eligible = eligible_subtotal(scope, lines);
    if !scope.is_empty() && eligible == 0 {
        return Err(Error::BadRequest(NO_MATCH_MESSAGE.to_string()));
    }
    evaluate_discount(discount, eligible, shipping_cents)
}

pub async fn load_scope<C: ConnectionTrait>(db: &C, discount_id: Uuid) -> Result<Vec<CouponScope>> {
    let rows = coupon_scopes::Entity::find()
        .filter(coupon_scopes::Column::DiscountId.eq(discount_id))
        .order_by_asc(coupon_scopes::Column::Kind)
        .order_by_asc(coupon_scopes::Column::Target)
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| CouponScope { kind: r.kind, target: r.target })
        .collect())
}

/// `items` is (product id, line total in cents) for each cart line.
pub async fn load_lines<C: ConnectionTrait>(db: &C, items: &[(Uuid, i64)]) -> Result<Vec<DiscountLine>> {
    let ids: Vec<Uuid> = items.iter().map(|(id, _)| *id).collect();
    let flags: HashMap<Uuid, bool> = products::Entity::find()
        .filter(products::Column::Id.is_in(ids.clone()))
        .all(db)
        .await?
        .into_iter()
        .map(|p| {
            (p.id, !p.price_on_request && !p.subscription_only
                && p.product_type != super::catalog::AFFILIATE_PRODUCT_TYPE)
        })
        .collect();
    let mut tags: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for row in product_tags::Entity::find()
        .filter(product_tags::Column::ProductId.is_in(ids.clone()))
        .all(db)
        .await?
    {
        // A coupon scope saved before accents were folded holds the old form of the slug.
        tags.entry(row.product_id).or_default().extend([
            slugify(&row.name),
            legacy_slugify(&row.name),
            row.slug,
        ]);
    }
    let mut cols: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    // A coupon for a category also covers its subcategories.
    let tree = collections::Entity::find().all(db).await?;
    for row in collection_products::Entity::find()
        .filter(collection_products::Column::ProductId.is_in(ids))
        .all(db)
        .await?
    {
        let entry = cols.entry(row.product_id).or_default();
        entry.extend(crate::services::collections::ancestors(&tree, row.collection_id));
        entry.insert(row.collection_id);
    }
    Ok(items
        .iter()
        .map(|(product_id, line_total_cents)| DiscountLine {
            product_id: *product_id,
            line_total_cents: *line_total_cents,
            tags: tags.remove(product_id).unwrap_or_default(),
            collection_ids: cols.remove(product_id).unwrap_or_default(),
            discountable: flags.get(product_id).copied().unwrap_or(false),
        })
        .collect())
}

/// Discount for a cart, in cents. A coupon without a scope sees the whole cart.
pub async fn evaluate_for_cart<C: ConnectionTrait>(
    db: &C,
    discount: &discounts::Model,
    items: &[(Uuid, i64)],
    shipping_cents: i64,
) -> Result<i64> {
    let scope = load_scope(db, discount.id).await?;
    if scope.is_empty() {
        let subtotal: i64 = items.iter().map(|(_, total)| *total).sum();
        return evaluate_discount(discount, subtotal, shipping_cents);
    }
    let lines = load_lines(db, items).await?;
    evaluate_scoped(discount, &scope, &lines, shipping_cents)
}

/// Checks the entries and returns them in their stored form: tags as slugs,
/// ids that exist, no repeats.
async fn normalize_scope<C: ConnectionTrait>(
    db: &C,
    raw: Option<Vec<CouponScope>>,
) -> Result<Vec<CouponScope>> {
    let mut out: Vec<CouponScope> = Vec::new();
    for entry in raw.unwrap_or_default() {
        let kind = entry.kind.trim().to_lowercase();
        if !SCOPE_KINDS.contains(&kind.as_str()) {
            return Err(Error::BadRequest(
                "invalid scope kind. Allowed: product, tag, collection".to_string(),
            ));
        }
        let target = if kind == "tag" {
            let slug = slugify(entry.target.trim());
            if slug.is_empty() || slug.chars().count() > 80 {
                return Err(Error::BadRequest("invalid tag in the coupon scope".to_string()));
            }
            slug
        } else {
            let id = Uuid::parse_str(entry.target.trim())
                .map_err(|_| Error::BadRequest(format!("scope {kind} must be an id")))?;
            let exists = if kind == "product" {
                products::Entity::find_by_id(id).one(db).await?.is_some()
            } else {
                collections::Entity::find_by_id(id).one(db).await?.is_some()
            };
            if !exists {
                return Err(Error::BadRequest(format!("scope {kind} '{id}' not found")));
            }
            id.to_string()
        };
        let rule = CouponScope { kind, target };
        if !out.contains(&rule) {
            out.push(rule);
        }
    }
    if out.len() > MAX_SCOPE_ENTRIES {
        return Err(Error::BadRequest(format!(
            "a coupon scope has at most {MAX_SCOPE_ENTRIES} entries"
        )));
    }
    Ok(out)
}

async fn replace_scope<C: ConnectionTrait>(
    db: &C,
    discount_id: Uuid,
    scope: &[CouponScope],
) -> Result<()> {
    coupon_scopes::Entity::delete_many()
        .filter(coupon_scopes::Column::DiscountId.eq(discount_id))
        .exec(db)
        .await?;
    for rule in scope {
        coupon_scopes::ActiveModel {
            discount_id: Set(discount_id),
            kind: Set(rule.kind.clone()),
            target: Set(rule.target.clone()),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

/// Adds the scope, with readable names, to coupons.
pub async fn with_scope<C: ConnectionTrait>(
    db: &C,
    items: Vec<discounts::Model>,
) -> Result<Vec<DiscountView>> {
    let ids: Vec<Uuid> = items.iter().map(|d| d.id).collect();
    let rows = coupon_scopes::Entity::find()
        .filter(coupon_scopes::Column::DiscountId.is_in(ids))
        .order_by_asc(coupon_scopes::Column::Kind)
        .order_by_asc(coupon_scopes::Column::Target)
        .all(db)
        .await?;
    let parse = |kind: &str| -> Vec<Uuid> {
        rows.iter()
            .filter(|r| r.kind == kind)
            .filter_map(|r| Uuid::parse_str(&r.target).ok())
            .collect()
    };
    let titles: HashMap<Uuid, String> = products::Entity::find()
        .filter(products::Column::Id.is_in(parse("product")))
        .all(db)
        .await?
        .into_iter()
        .map(|p| (p.id, p.title))
        .collect();
    let names: HashMap<Uuid, String> = collections::Entity::find()
        .filter(collections::Column::Id.is_in(parse("collection")))
        .all(db)
        .await?
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();
    Ok(items
        .into_iter()
        .map(|discount| {
            let scope = rows
                .iter()
                .filter(|r| r.discount_id == discount.id)
                .map(|r| {
                    let id = Uuid::parse_str(&r.target).ok();
                    let label = match r.kind.as_str() {
                        "product" => id.and_then(|i| titles.get(&i).cloned()),
                        "collection" => id.and_then(|i| names.get(&i).cloned()),
                        _ => None,
                    }
                    .unwrap_or_else(|| r.target.clone());
                    CouponScopeView { kind: r.kind.clone(), target: r.target.clone(), label }
                })
                .collect();
            DiscountView { discount, scope }
        })
        .collect())
}

async fn with_scope_one<C: ConnectionTrait>(db: &C, item: discounts::Model) -> Result<DiscountView> {
    Ok(with_scope(db, vec![item]).await?.remove(0))
}

/// Valida elegibilidade do cupom e calcula o desconto em centavos (`i64`).
pub fn evaluate_discount(
    discount: &discounts::Model,
    subtotal_cents: i64,
    shipping_cents: i64,
) -> Result<i64> {
    if !discount.is_active {
        return Err(Error::BadRequest("coupon is inactive".to_string()));
    }

    let now = Utc::now().fixed_offset();
    if let Some(starts) = discount.starts_at {
        if now < starts {
            return Err(Error::BadRequest("coupon is not valid yet".to_string()));
        }
    }
    if let Some(ends) = discount.ends_at {
        if now > ends {
            return Err(Error::BadRequest("coupon has expired".to_string()));
        }
    }

    if let Some(max_uses) = discount.max_uses {
        if discount.uses_count >= max_uses {
            return Err(Error::BadRequest(
                "coupon usage limit reached".to_string(),
            ));
        }
    }

    if subtotal_cents < discount.min_order_cents {
        return Err(Error::BadRequest(format!(
            "minimum order amount not reached ({} cents required)",
            discount.min_order_cents
        )));
    }

    let amount = match discount.discount_type.as_str() {
        "percentage" => (subtotal_cents * discount.value) / 100,
        "fixed_amount" => discount.value.min(subtotal_cents),
        "free_shipping" => shipping_cents,
        _ => 0,
    };

    Ok(amount.max(0))
}

pub async fn list_discounts(ctx: &AppContext) -> Result<Vec<DiscountView>> {
    let items = discounts::Entity::find()
        .order_by_desc(discounts::Column::CreatedAt)
        .all(&ctx.db)
        .await?;
    with_scope(&ctx.db, items).await
}

pub async fn find_by_code(
    ctx: &AppContext,
    code: &str,
) -> Result<Option<discounts::Model>> {
    let normalized = normalize_code(code);
    let item = discounts::Entity::find()
        .filter(discounts::Column::Code.eq(normalized))
        .one(&ctx.db)
        .await?;
    Ok(item)
}

/// The window must end after it starts, and a per-customer limit is at least 1.
pub fn validate_window_and_limits(
    starts_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    ends_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    max_uses_per_customer: Option<i32>,
) -> Result<()> {
    if let (Some(starts), Some(ends)) = (starts_at, ends_at) {
        if ends <= starts {
            return Err(Error::BadRequest("ends_at must be after starts_at".to_string()));
        }
    }
    if max_uses_per_customer.is_some_and(|n| n < 1) {
        return Err(Error::BadRequest(
            "max_uses_per_customer must be at least 1 (omit it for no limit)".to_string(),
        ));
    }
    Ok(())
}

/// Who is buying, for the rules that look at the buyer's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Buyer {
    /// A signed-in customer: identified by the account.
    Account(Uuid),
    /// A guest: identified by the e-mail of the order, trimmed and lowercased.
    Guest(String),
    /// A guest with no e-mail: nothing to identify.
    Unknown,
}

impl Buyer {
    pub fn new(customer_id: Option<Uuid>, email: Option<&str>) -> Self {
        match (customer_id, normalize_email(email)) {
            (Some(id), _) => Buyer::Account(id),
            (None, Some(email)) => Buyer::Guest(email),
            (None, None) => Buyer::Unknown,
        }
    }
}

/// E-mail as compared between orders: trimmed and lowercased. Empty is no e-mail.
pub fn normalize_email(raw: Option<&str>) -> Option<String> {
    let email = raw?.trim().to_lowercase();
    (!email.is_empty()).then_some(email)
}

/// What a buyer already did, as the coupon rules count it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuyerHistory {
    /// Orders of the buyer in a paid or later state.
    pub purchases: u64,
    /// Orders of the buyer that used this coupon and still hold the use.
    pub coupon_uses: u64,
}

/// Does the coupon look at the buyer at all?
pub fn has_buyer_rules(discount: &discounts::Model) -> bool {
    discount.first_order_only || discount.max_uses_per_customer.is_some()
}

/// Applies the first-purchase and per-customer rules to a history. A first-purchase coupon
/// is also used once per customer: an order waiting for payment is not a purchase yet, but it
/// already holds the use, so two checkouts at the same time cannot both get the coupon.
pub fn check_buyer_history(discount: &discounts::Model, history: &BuyerHistory) -> Result<()> {
    if discount.first_order_only && history.purchases > 0 {
        return Err(Error::BadRequest(FIRST_ORDER_MESSAGE.to_string()));
    }
    let limit = match (discount.first_order_only, discount.max_uses_per_customer) {
        (true, Some(n)) => Some(i64::from(n).min(1)),
        (true, None) => Some(1),
        (false, n) => n.map(i64::from),
    };
    if limit.is_some_and(|limit| history.coupon_uses as i64 >= limit) {
        return Err(Error::BadRequest(ALREADY_USED_MESSAGE.to_string()));
    }
    Ok(())
}

fn buyer_condition(buyer: &Buyer) -> Option<Condition> {
    match buyer {
        Buyer::Account(id) => Some(Condition::all().add(orders::Column::CustomerId.eq(*id))),
        Buyer::Guest(email) => {
            let same = Expr::cust_with_values(
                "lower(btrim(orders.customer_email)) = $1",
                [email.as_str()],
            );
            Some(Condition::all().add(same))
        }
        Buyer::Unknown => None,
    }
}

/// Counts what the buyer did before. Cancelled orders and reservations that ran out are not
/// counted, so a released order never burns a use.
pub async fn buyer_history<C: ConnectionTrait>(
    db: &C,
    buyer: &Buyer,
    code: &str,
) -> Result<BuyerHistory> {
    let Some(who) = buyer_condition(buyer) else {
        return Ok(BuyerHistory::default());
    };
    let now = Utc::now().fixed_offset();
    let purchases = orders::Entity::find()
        .filter(who.clone())
        .filter(orders::Column::Status.is_in(PURCHASE_STATUSES))
        .count(db)
        .await?;
    let holds_use = Condition::any()
        .add(orders::Column::Status.ne("pending_payment"))
        .add(orders::Column::ReservationExpiresAt.is_null())
        .add(orders::Column::ReservationExpiresAt.gt(now));
    let coupon_uses = orders::Entity::find()
        .filter(who)
        .filter(orders::Column::DiscountCode.eq(code))
        .filter(orders::Column::Status.ne("canceled"))
        .filter(holds_use)
        .count(db)
        .await?;
    Ok(BuyerHistory { purchases, coupon_uses })
}

/// Final check at checkout, inside the transaction that holds the coupon row. Does nothing for a
/// coupon without these rules, so old coupons behave as before.
pub async fn enforce_buyer_rules<C: ConnectionTrait>(
    db: &C,
    discount: &discounts::Model,
    buyer: &Buyer,
) -> Result<()> {
    if !has_buyer_rules(discount) {
        return Ok(());
    }
    if *buyer == Buyer::Unknown {
        return Err(Error::BadRequest(EMAIL_NEEDED_MESSAGE.to_string()));
    }
    let history = buyer_history(db, buyer, &discount.code).await?;
    check_buyer_history(discount, &history)
}

fn discount_snapshot(d: &discounts::Model, scope: &[CouponScope]) -> Value {
    let scope: Vec<String> = scope.iter().map(|r| format!("{}:{}", r.kind, r.target)).collect();
    json!({
        "scope": scope,
        "code": d.code,
        "name": d.name,
        "discount_type": d.discount_type,
        "value": d.value,
        "min_order_cents": d.min_order_cents,
        "max_uses": d.max_uses,
        "starts_at": d.starts_at,
        "ends_at": d.ends_at,
        "is_active": d.is_active,
        "first_order_only": d.first_order_only,
        "max_uses_per_customer": d.max_uses_per_customer,
    })
}

pub async fn create_discount(
    ctx: &AppContext,
    input: CreateDiscountInput,
    actor: &AuditActor,
) -> Result<DiscountView> {
    let code = normalize_code(&input.code);
    let name = input.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(Error::BadRequest("code and name are required".to_string()));
    }

    if !ALLOWED_TYPES.contains(&input.discount_type.as_str()) {
        return Err(Error::BadRequest(
            "invalid discount_type. Allowed: percentage, fixed_amount, free_shipping".to_string(),
        ));
    }

    if input.discount_type == "percentage" && !(1..=100).contains(&input.value) {
        return Err(Error::BadRequest(
            "percentage value must be between 1 and 100".to_string(),
        ));
    }
    if input.discount_type == "fixed_amount" && input.value <= 0 {
        return Err(Error::BadRequest(
            "fixed_amount value (in cents) must be greater than zero".to_string(),
        ));
    }

    validate_window_and_limits(input.starts_at, input.ends_at, input.max_uses_per_customer)?;

    if find_by_code(ctx, &code).await?.is_some() {
        return Err(Error::BadRequest(format!("coupon code '{code}' already exists")));
    }

    let scope = normalize_scope(&ctx.db, input.scope).await?;

    let now = Utc::now().fixed_offset();
    let created = discounts::ActiveModel {
        id: Set(Uuid::new_v4()),
        code: Set(code),
        name: Set(name),
        discount_type: Set(input.discount_type),
        value: Set(input.value),
        min_order_cents: Set(input.min_order_cents.unwrap_or(0).max(0)),
        max_uses: Set(input.max_uses),
        uses_count: Set(0),
        starts_at: Set(input.starts_at),
        ends_at: Set(input.ends_at),
        is_active: Set(input.is_active.unwrap_or(true)),
        first_order_only: Set(input.first_order_only.unwrap_or(false)),
        max_uses_per_customer: Set(input.max_uses_per_customer),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;

    replace_scope(&ctx.db, created.id, &scope).await?;

    let changes = audit::diff_objects(&json!({}), &discount_snapshot(&created, &scope));
    audit::record(
        &ctx.db,
        actor,
        "discount.create",
        "discount",
        created.id.to_string(),
        changes,
    )
    .await?;

    with_scope_one(&ctx.db, created).await
}

pub async fn update_discount(
    ctx: &AppContext,
    id: Uuid,
    input: UpdateDiscountInput,
    actor: &AuditActor,
) -> Result<DiscountView> {
    let existing = discounts::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let old_scope = load_scope(&ctx.db, id).await?;
    let before_snap = discount_snapshot(&existing, &old_scope);

    let code = normalize_code(&input.code);
    let name = input.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(Error::BadRequest("code and name are required".to_string()));
    }
    if !ALLOWED_TYPES.contains(&input.discount_type.as_str()) {
        return Err(Error::BadRequest(
            "invalid discount_type. Allowed: percentage, fixed_amount, free_shipping".to_string(),
        ));
    }
    if input.discount_type == "percentage" && !(1..=100).contains(&input.value) {
        return Err(Error::BadRequest(
            "percentage value must be between 1 and 100".to_string(),
        ));
    }
    if input.discount_type == "fixed_amount" && input.value <= 0 {
        return Err(Error::BadRequest(
            "fixed_amount value (in cents) must be greater than zero".to_string(),
        ));
    }
    validate_window_and_limits(input.starts_at, input.ends_at, input.max_uses_per_customer)?;
    if let Some(other) = find_by_code(ctx, &code).await? {
        if other.id != id {
            return Err(Error::BadRequest(format!("coupon code '{code}' already exists")));
        }
    }

    let scope = normalize_scope(&ctx.db, input.scope).await?;

    let is_active = input.is_active.unwrap_or(existing.is_active);
    let mut active: discounts::ActiveModel = existing.into();
    active.code = Set(code);
    active.name = Set(name);
    active.discount_type = Set(input.discount_type);
    active.value = Set(input.value);
    active.min_order_cents = Set(input.min_order_cents.unwrap_or(0).max(0));
    active.max_uses = Set(input.max_uses);
    active.starts_at = Set(input.starts_at);
    active.ends_at = Set(input.ends_at);
    active.is_active = Set(is_active);
    active.first_order_only = Set(input.first_order_only.unwrap_or(false));
    active.max_uses_per_customer = Set(input.max_uses_per_customer);
    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;
    replace_scope(&ctx.db, id, &scope).await?;

    let diff = audit::diff_objects(&before_snap, &discount_snapshot(&updated, &scope));
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        audit::record(
            &ctx.db,
            actor,
            "discount.update",
            "discount",
            id.to_string(),
            diff,
        )
        .await?;
    }

    with_scope_one(&ctx.db, updated).await
}

pub async fn toggle_discount(
    ctx: &AppContext,
    id: Uuid,
    is_active: bool,
    actor: &AuditActor,
) -> Result<DiscountView> {
    let existing = discounts::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let was_active = existing.is_active;
    let code = existing.code.clone();
    let mut active: discounts::ActiveModel = existing.into();
    active.is_active = Set(is_active);
    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    if was_active != updated.is_active {
        audit::record(
            &ctx.db,
            actor,
            "discount.toggle",
            "discount",
            id.to_string(),
            json!({
                "code": code,
                "is_active": { "before": was_active, "after": updated.is_active },
            }),
        )
        .await?;
    }

    with_scope_one(&ctx.db, updated).await
}

pub async fn delete_discount(ctx: &AppContext, id: Uuid, actor: &AuditActor) -> Result<()> {
    let existing = discounts::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    let before_snap = discount_snapshot(&existing, &load_scope(&ctx.db, id).await?);

    let res = discounts::Entity::delete_by_id(id).exec(&ctx.db).await?;
    if res.rows_affected == 0 {
        return Err(Error::NotFound);
    }

    let changes = audit::diff_objects(&before_snap, &json!({}));
    audit::record(
        &ctx.db,
        actor,
        "discount.delete",
        "discount",
        id.to_string(),
        changes,
    )
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coupon(kind: &str, value: i64, min: i64) -> discounts::Model {
        let now = Utc::now().fixed_offset();
        discounts::Model {
            id: Uuid::new_v4(),
            code: "X".into(),
            name: "X".into(),
            discount_type: kind.into(),
            value,
            min_order_cents: min,
            max_uses: None,
            uses_count: 0,
            starts_at: None,
            ends_at: None,
            is_active: true,
            first_order_only: false,
            max_uses_per_customer: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn line(total: i64, tags: &[&str], cols: &[Uuid]) -> DiscountLine {
        DiscountLine {
            product_id: Uuid::new_v4(),
            line_total_cents: total,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            collection_ids: cols.iter().copied().collect(),
            discountable: true,
        }
    }

    fn rule(kind: &str, target: impl ToString) -> CouponScope {
        CouponScope { kind: kind.into(), target: target.to_string() }
    }

    #[test]
    fn whole_store_keeps_old_maths() {
        let lines = [line(10_000, &[], &[]), line(5_000, &["retro"], &[])];
        let c = coupon("percentage", 10, 0);
        assert_eq!(evaluate_scoped(&c, &[], &lines, 0).unwrap(), 1_500);
        assert_eq!(
            evaluate_scoped(&c, &[], &lines, 0).unwrap(),
            evaluate_discount(&c, 15_000, 0).unwrap()
        );
    }

    #[test]
    fn product_scope_matches_only_that_product() {
        let lines = [line(10_000, &[], &[]), line(5_000, &[], &[])];
        let scope = [rule("product", lines[1].product_id)];
        assert_eq!(eligible_subtotal(&scope, &lines), 5_000);
        let c = coupon("percentage", 20, 0);
        assert_eq!(evaluate_scoped(&c, &scope, &lines, 0).unwrap(), 1_000);
    }

    #[test]
    fn tag_scope_matches_tagged_lines() {
        let lines = [line(10_000, &["retro", "snes"], &[]), line(5_000, &["novo"], &[])];
        let scope = [rule("tag", "retro")];
        let c = coupon("percentage", 20, 0);
        assert_eq!(evaluate_scoped(&c, &scope, &lines, 0).unwrap(), 2_000);
    }

    #[test]
    fn collection_scope_matches_members() {
        let col = Uuid::new_v4();
        let lines = [line(30_000, &[], &[col]), line(5_000, &[], &[Uuid::new_v4()])];
        let scope = [rule("collection", col)];
        let c = coupon("fixed_amount", 1_000, 0);
        assert_eq!(evaluate_scoped(&c, &scope, &lines, 0).unwrap(), 1_000);
    }

    #[test]
    fn mixed_cart_and_several_rules_use_any_match() {
        let col = Uuid::new_v4();
        let lines = [
            line(10_000, &["retro"], &[]),
            line(20_000, &[], &[col]),
            line(40_000, &["outro"], &[]),
        ];
        let scope = [rule("tag", "retro"), rule("collection", col)];
        assert_eq!(eligible_subtotal(&scope, &lines), 30_000);
        let c = coupon("percentage", 10, 0);
        assert_eq!(evaluate_scoped(&c, &scope, &lines, 0).unwrap(), 3_000);
    }

    #[test]
    fn no_match_fails_with_clear_message() {
        let lines = [line(10_000, &["novo"], &[])];
        let scope = [rule("tag", "retro")];
        let c = coupon("percentage", 10, 0);
        let err = evaluate_scoped(&c, &scope, &lines, 0).unwrap_err();
        assert!(err.to_string().contains(NO_MATCH_MESSAGE));
    }

    #[test]
    fn fixed_amount_is_capped_at_matching_subtotal() {
        let lines = [line(800, &["retro"], &[]), line(50_000, &[], &[])];
        let scope = [rule("tag", "retro")];
        let c = coupon("fixed_amount", 1_000, 0);
        assert_eq!(evaluate_scoped(&c, &scope, &lines, 0).unwrap(), 800);
    }

    #[test]
    fn minimum_order_counts_only_matching_lines() {
        let lines = [line(3_000, &["retro"], &[]), line(50_000, &[], &[])];
        let scope = [rule("tag", "retro")];
        let c = coupon("percentage", 10, 5_000);
        assert!(evaluate_scoped(&c, &scope, &lines, 0).is_err());
        // The same minimum on a whole-store coupon counts the whole bag.
        assert_eq!(evaluate_scoped(&c, &[], &lines, 0).unwrap(), 5_300);
    }

    #[test]
    fn undiscountable_lines_never_count() {
        let mut on_request = line(10_000, &["retro"], &[]);
        on_request.discountable = false;
        let lines = [on_request, line(2_000, &["retro"], &[])];
        let scope = [rule("tag", "retro")];
        let c = coupon("percentage", 50, 0);
        assert_eq!(evaluate_scoped(&c, &scope, &lines, 0).unwrap(), 1_000);
        let only = [lines[0].clone()];
        assert!(evaluate_scoped(&c, &scope, &only, 0).is_err());
    }

    #[test]
    fn free_shipping_needs_a_matching_line() {
        let lines = [line(10_000, &["retro"], &[])];
        let c = coupon("free_shipping", 0, 0);
        assert_eq!(evaluate_scoped(&c, &[rule("tag", "retro")], &lines, 1_500).unwrap(), 1_500);
        assert!(evaluate_scoped(&c, &[rule("tag", "x")], &lines, 1_500).is_err());
    }

    fn buyer_coupon(first: bool, per_customer: Option<i32>) -> discounts::Model {
        discounts::Model {
            first_order_only: first,
            max_uses_per_customer: per_customer,
            ..coupon("percentage", 10, 0)
        }
    }

    fn history(purchases: u64, coupon_uses: u64) -> BuyerHistory {
        BuyerHistory { purchases, coupon_uses }
    }

    #[test]
    fn first_order_coupon_accepts_a_buyer_with_no_purchase() {
        let c = buyer_coupon(true, None);
        assert!(check_buyer_history(&c, &history(0, 0)).is_ok());
    }

    #[test]
    fn first_order_coupon_refuses_a_buyer_who_already_bought() {
        let c = buyer_coupon(true, None);
        let err = check_buyer_history(&c, &history(1, 0)).unwrap_err();
        assert!(err.to_string().contains(FIRST_ORDER_MESSAGE));
    }

    #[test]
    fn first_order_coupon_is_held_by_an_order_waiting_payment() {
        // The earlier order is not paid (no purchase) but holds the use.
        let c = buyer_coupon(true, None);
        let err = check_buyer_history(&c, &history(0, 1)).unwrap_err();
        assert!(err.to_string().contains(ALREADY_USED_MESSAGE));
    }

    #[test]
    fn a_released_order_does_not_burn_the_use() {
        // The history counts only live orders: a canceled one arrives here as zero uses.
        let c = buyer_coupon(true, Some(1));
        assert!(check_buyer_history(&c, &history(0, 0)).is_ok());
    }

    #[test]
    fn per_customer_limit_allows_up_to_the_limit() {
        let c = buyer_coupon(false, Some(2));
        assert!(check_buyer_history(&c, &history(5, 0)).is_ok());
        assert!(check_buyer_history(&c, &history(5, 1)).is_ok());
        let err = check_buyer_history(&c, &history(5, 2)).unwrap_err();
        assert!(err.to_string().contains(ALREADY_USED_MESSAGE));
    }

    #[test]
    fn no_limit_means_no_check() {
        let c = buyer_coupon(false, None);
        assert!(!has_buyer_rules(&c));
        assert!(check_buyer_history(&c, &history(50, 50)).is_ok());
    }

    #[test]
    fn first_order_and_a_limit_above_one_still_use_once() {
        let c = buyer_coupon(true, Some(3));
        assert!(check_buyer_history(&c, &history(0, 1)).is_err());
    }

    #[test]
    fn guest_email_is_trimmed_and_lowercased() {
        assert_eq!(normalize_email(Some("  Ana@Mail.COM ")), Some("ana@mail.com".into()));
        assert_eq!(normalize_email(Some("   ")), None);
        assert_eq!(normalize_email(None), None);
        assert_eq!(
            Buyer::new(None, Some(" A@B.com ")),
            Buyer::Guest("a@b.com".into())
        );
    }

    #[test]
    fn signed_in_customer_is_identified_by_the_account() {
        let id = Uuid::new_v4();
        assert_eq!(Buyer::new(Some(id), Some("x@y.com")), Buyer::Account(id));
        assert_eq!(Buyer::new(None, None), Buyer::Unknown);
    }

    #[test]
    fn window_must_end_after_it_starts() {
        let start = chrono::DateTime::parse_from_rfc3339("2026-03-01T00:00:00-03:00").unwrap();
        let end = chrono::DateTime::parse_from_rfc3339("2026-03-31T23:59:59-03:00").unwrap();
        assert!(validate_window_and_limits(Some(start), Some(end), None).is_ok());
        assert!(validate_window_and_limits(Some(start), None, None).is_ok());
        assert!(validate_window_and_limits(None, Some(end), None).is_ok());
        let err = validate_window_and_limits(Some(end), Some(start), None).unwrap_err();
        assert!(err.to_string().contains("ends_at must be after starts_at"));
        assert!(validate_window_and_limits(Some(start), Some(start), None).is_err());
    }

    #[test]
    fn per_customer_limit_must_be_at_least_one() {
        assert!(validate_window_and_limits(None, None, Some(1)).is_ok());
        assert!(validate_window_and_limits(None, None, Some(0)).is_err());
        assert!(validate_window_and_limits(None, None, Some(-2)).is_err());
    }

    #[test]
    fn inputs_parse_dates_with_offset_and_null_clears() {
        let input: CreateDiscountInput = serde_json::from_value(json!({
            "code": "A", "name": "A", "discount_type": "percentage", "value": 10,
            "starts_at": "2026-03-01T00:00:00-03:00", "ends_at": "2026-03-31T23:59:59Z",
            "first_order_only": true, "max_uses_per_customer": 2
        }))
        .unwrap();
        assert!(input.starts_at.is_some() && input.ends_at.is_some());
        assert_eq!(input.first_order_only, Some(true));
        let cleared: UpdateDiscountInput = serde_json::from_value(json!({
            "code": "A", "name": "A", "discount_type": "percentage", "value": 10,
            "starts_at": null
        }))
        .unwrap();
        assert!(cleared.starts_at.is_none() && cleared.ends_at.is_none());
        assert!(cleared.max_uses_per_customer.is_none());
        let bad = serde_json::from_value::<CreateDiscountInput>(json!({
            "code": "A", "name": "A", "discount_type": "percentage", "value": 10,
            "starts_at": "2026-03-01"
        }));
        assert!(bad.is_err());
    }
}
