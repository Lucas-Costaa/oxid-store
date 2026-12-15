use std::collections::HashMap;

use chrono::{Duration, Utc};
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    models::{cart_items, carts, product_images, product_variants, products},
    services::{catalog::AFFILIATE_PRODUCT_TYPE, discounts, store_settings},
};

const DEFAULT_CART_TTL_DAYS: i64 = 7;
/// Most units of one item in a cart. Keeps quantities and totals far from integer overflow.
pub const MAX_QUANTITY: i32 = 10_000;

/// The quantity of a cart line after adding `add` units to the `current` ones.
fn line_quantity(current: i32, add: i32) -> Result<i32> {
    current
        .checked_add(add)
        .filter(|total| add > 0 && *total > 0 && *total <= MAX_QUANTITY)
        .ok_or_else(|| {
            Error::BadRequest(format!("quantity must be between 1 and {MAX_QUANTITY}"))
        })
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct AddCartItemInput {
    pub variant_id: Uuid,
    pub quantity: i32,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateCartItemInput {
    pub quantity: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CartItemView {
    pub id: Uuid,
    pub variant_id: Uuid,
    pub product_id: Uuid,
    pub product_title: String,
    pub product_slug: String,
    pub sku: String,
    pub variant_title: String,
    pub quantity: i32,
    pub unit_price_cents: i64,
    pub line_total_cents: i64,
    pub available_stock: i32,
    pub weight_grams: i32,
    pub image_url: Option<String>,
    /// A digital item needs no shipping address.
    pub is_digital: bool,
    /// Only local physical purchases are eligible for a shipping quote.
    pub requires_shipping: bool,
    /// A stale cart line retained so the customer can remove it.
    pub is_affiliate: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ApplyCouponInput {
    pub code: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CartView {
    pub id: Uuid,
    pub customer_id: Option<Uuid>,
    pub currency: String,
    pub expires_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub items: Vec<CartItemView>,
    pub items_count: i32,
    pub subtotal_cents: i64,
    pub discount_code: Option<String>,
    pub discount_cents: i64,
    /// The coupon is for a first purchase only. It cannot be checked for a guest until checkout,
    /// so the theme can warn that it will be checked there.
    pub discount_first_order_only: bool,
    /// How many orders of one customer may use the coupon. Null: no limit.
    pub discount_max_uses_per_customer: Option<i32>,
    pub total_cents: i64,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

/// The cart uses the store currency. There is no conversion, so a currency sent by the client is
/// never used: prices are amounts in the store currency.
pub async fn create_cart(ctx: &AppContext, customer_id: Option<Uuid>) -> Result<CartView> {
    let currency = store_settings::get_settings(ctx).await?.default_currency;

    let now = Utc::now().fixed_offset();
    let expires_at = (Utc::now() + Duration::days(DEFAULT_CART_TTL_DAYS)).fixed_offset();

    let cart = carts::ActiveModel {
        id: Set(Uuid::new_v4()),
        customer_id: Set(customer_id),
        currency: Set(currency),
        discount_code: Set(None),
        expires_at: Set(Some(expires_at)),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;

    get_cart(ctx, cart.id).await
}

pub async fn get_cart(ctx: &AppContext, cart_id: Uuid) -> Result<CartView> {
    let cart = carts::Entity::find_by_id(cart_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let raw_items = cart_items::Entity::find()
        .filter(cart_items::Column::CartId.eq(cart.id))
        .order_by_asc(cart_items::Column::CreatedAt)
        .all(&ctx.db)
        .await?;

    if raw_items.is_empty() {
        return Ok(CartView {
            id: cart.id,
            customer_id: cart.customer_id,
            currency: cart.currency,
            expires_at: cart.expires_at,
            items: vec![],
            items_count: 0,
            subtotal_cents: 0,
            discount_code: cart.discount_code,
            discount_cents: 0,
            discount_first_order_only: false,
            discount_max_uses_per_customer: None,
            total_cents: 0,
            created_at: cart.created_at,
            updated_at: cart.updated_at,
        });
    }

    let variant_ids: Vec<Uuid> = raw_items.iter().map(|i| i.variant_id).collect();
    let variants = product_variants::Entity::find()
        .filter(product_variants::Column::Id.is_in(variant_ids))
        .all(&ctx.db)
        .await?;

    let product_ids: Vec<Uuid> = variants.iter().map(|v| v.product_id).collect();
    let prods = products::Entity::find()
        .filter(products::Column::Id.is_in(product_ids.clone()))
        .all(&ctx.db)
        .await?;

    let images = product_images::Entity::find()
        .filter(product_images::Column::ProductId.is_in(product_ids))
        .order_by_asc(product_images::Column::Position)
        .all(&ctx.db)
        .await?;

    let mut product_image_map: HashMap<Uuid, String> = HashMap::new();
    for img in images {
        product_image_map.entry(img.product_id).or_insert(img.url);
    }

    let variant_map: HashMap<Uuid, product_variants::Model> =
        variants.into_iter().map(|v| (v.id, v)).collect();
    let product_map: HashMap<Uuid, products::Model> =
        prods.into_iter().map(|p| (p.id, p)).collect();

    let mut items = Vec::with_capacity(raw_items.len());
    let mut items_count = 0i32;
    let mut subtotal_cents = 0i64;

    for item in raw_items {
        let Some(variant) = variant_map.get(&item.variant_id) else {
            continue;
        };
        let Some(product) = product_map.get(&variant.product_id) else {
            continue;
        };

        let is_affiliate = product.product_type == AFFILIATE_PRODUCT_TYPE;
        let unit_price_cents = if is_affiliate { 0 } else { item.unit_price_cents };
        let line_total_cents = unit_price_cents * i64::from(item.quantity);
        if !is_affiliate {
            items_count += item.quantity;
        }
        subtotal_cents += line_total_cents;

        let image_url = variant
            .image_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .or_else(|| product_image_map.get(&product.id).cloned());

        items.push(CartItemView {
            id: item.id,
            variant_id: item.variant_id,
            product_id: product.id,
            product_title: product.title.clone(),
            product_slug: product.slug.clone(),
            sku: variant.sku.clone(),
            variant_title: variant.title.clone(),
            quantity: item.quantity,
            unit_price_cents,
            line_total_cents,
            available_stock: match product.product_type.as_str() {
                AFFILIATE_PRODUCT_TYPE => 0,
                "digital" => super::catalog::UNLIMITED_STOCK,
                _ => variant.available_stock(),
            },
            weight_grams: if product.product_type == AFFILIATE_PRODUCT_TYPE { 0 } else { variant.weight_grams },
            image_url,
            is_digital: product.product_type == "digital",
            requires_shipping: product.product_type == "physical",
            is_affiliate,
        });
    }

    let mut discount_cents = 0i64;
    let mut first_order_only = false;
    let mut max_uses_per_customer = None;
    if let Some(code) = &cart.discount_code {
        if let Ok(Some(discount)) = discounts::find_by_code(ctx, code).await {
            first_order_only = discount.first_order_only;
            max_uses_per_customer = discount.max_uses_per_customer;
            let lines: Vec<(Uuid, i64)> =
                items.iter().filter(|i| !i.is_affiliate).map(|i| (i.product_id, i.line_total_cents)).collect();
            if let Ok(val) = discounts::evaluate_for_cart(&ctx.db, &discount, &lines, 0).await {
                discount_cents = val;
            }
        }
    }
    let total_cents = (subtotal_cents - discount_cents).max(0);

    Ok(CartView {
        id: cart.id,
        customer_id: cart.customer_id,
        currency: cart.currency,
        expires_at: cart.expires_at,
        items,
        items_count,
        subtotal_cents,
        discount_code: cart.discount_code,
        discount_cents,
        discount_first_order_only: first_order_only,
        discount_max_uses_per_customer: max_uses_per_customer,
        total_cents,
        created_at: cart.created_at,
        updated_at: cart.updated_at,
    })
}

/// `signed_in` is the customer of the request, if any. Only a signed-in customer is checked against
/// their own order history here. A guest is not: the endpoint is public, so answering by e-mail
/// would tell anyone whether an address has bought. Checkout is the final check.
pub async fn apply_coupon(
    ctx: &AppContext,
    cart_id: Uuid,
    raw_code: &str,
    signed_in: Option<Uuid>,
) -> Result<CartView> {
    let view = get_cart(ctx, cart_id).await?;
    let code = discounts::normalize_code(raw_code);
    let discount = discounts::find_by_code(ctx, &code)
        .await?
        .ok_or_else(|| Error::BadRequest(format!("coupon '{code}' not found")))?;

    let lines: Vec<(Uuid, i64)> =
        view.items.iter().map(|i| (i.product_id, i.line_total_cents)).collect();
    discounts::evaluate_for_cart(&ctx.db, &discount, &lines, 0).await?;
    if let Some(id) = signed_in {
        discounts::enforce_buyer_rules(&ctx.db, &discount, &discounts::Buyer::Account(id)).await?;
    }

    let cart = carts::Entity::find_by_id(cart_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut active: carts::ActiveModel = cart.into();
    active.discount_code = Set(Some(discount.code));
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&ctx.db).await?;

    get_cart(ctx, cart_id).await
}

pub async fn remove_coupon(ctx: &AppContext, cart_id: Uuid) -> Result<CartView> {
    let cart = carts::Entity::find_by_id(cart_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let mut active: carts::ActiveModel = cart.into();
    active.discount_code = Set(None);
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&ctx.db).await?;

    get_cart(ctx, cart_id).await
}

pub async fn add_item(
    ctx: &AppContext,
    cart_id: Uuid,
    input: AddCartItemInput,
) -> Result<CartView> {
    line_quantity(0, input.quantity)?;

    // Garante que o carrinho existe
    carts::Entity::find_by_id(cart_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let variant = product_variants::Entity::find_by_id(input.variant_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::BadRequest("variant not found".to_string()))?;

    let product = products::Entity::find_by_id(variant.product_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::BadRequest("product not found".to_string()))?;

    if product.status != "active" {
        return Err(Error::BadRequest(
            "product is not active for purchase".to_string(),
        ));
    }

    if product.product_type == AFFILIATE_PRODUCT_TYPE {
        return Err(Error::BadRequest(
            "affiliate products are sold by a marketplace".to_string(),
        ));
    }

    if product.price_on_request {
        return Err(Error::BadRequest(
            "product price is on request".to_string(),
        ));
    }

    if product.subscription_only {
        return Err(Error::BadRequest(
            "product is sold by subscription only".to_string(),
        ));
    }

    let existing = cart_items::Entity::find()
        .filter(cart_items::Column::CartId.eq(cart_id))
        .filter(cart_items::Column::VariantId.eq(variant.id))
        .one(&ctx.db)
        .await?;

    let desired_qty = line_quantity(
        existing.as_ref().map_or(0, |item| item.quantity),
        input.quantity,
    )?;

    let available = if product.product_type == "digital" {
        super::catalog::UNLIMITED_STOCK
    } else {
        variant.available_stock()
    };
    if desired_qty > available {
        return Err(Error::BadRequest(format!(
            "insufficient stock for SKU '{}': requested {desired_qty}, available {available}",
            variant.sku
        )));
    }

    let now = Utc::now().fixed_offset();
    if let Some(item) = existing {
        let mut active: cart_items::ActiveModel = item.into();
        active.quantity = Set(desired_qty);
        active.unit_price_cents = Set(variant.price_cents);
        active.updated_at = Set(now);
        active.update(&ctx.db).await?;
    } else {
        cart_items::ActiveModel {
            id: Set(Uuid::new_v4()),
            cart_id: Set(cart_id),
            variant_id: Set(variant.id),
            quantity: Set(desired_qty),
            unit_price_cents: Set(variant.price_cents),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&ctx.db)
        .await?;
    }

    get_cart(ctx, cart_id).await
}

pub async fn update_item_quantity(
    ctx: &AppContext,
    cart_id: Uuid,
    item_id: Uuid,
    input: UpdateCartItemInput,
) -> Result<CartView> {
    let item = cart_items::Entity::find_by_id(item_id)
        .filter(cart_items::Column::CartId.eq(cart_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    if input.quantity <= 0 {
        cart_items::Entity::delete_by_id(item.id)
            .exec(&ctx.db)
            .await?;
        return get_cart(ctx, cart_id).await;
    }

    line_quantity(0, input.quantity)?;

    let variant = product_variants::Entity::find_by_id(item.variant_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let product = products::Entity::find_by_id(variant.product_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if product.product_type == AFFILIATE_PRODUCT_TYPE {
        return Err(Error::BadRequest(
            "affiliate products are sold by a marketplace".to_string(),
        ));
    }
    let available = if product.product_type == "digital" {
        super::catalog::UNLIMITED_STOCK
    } else {
        variant.available_stock()
    };
    if input.quantity > available {
        return Err(Error::BadRequest(format!(
            "insufficient stock for SKU '{}': requested {}, available {available}",
            variant.sku, input.quantity
        )));
    }

    let mut active: cart_items::ActiveModel = item.into();
    active.quantity = Set(input.quantity);
    active.unit_price_cents = Set(variant.price_cents);
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&ctx.db).await?;

    get_cart(ctx, cart_id).await
}

pub async fn remove_item(ctx: &AppContext, cart_id: Uuid, item_id: Uuid) -> Result<CartView> {
    let item = cart_items::Entity::find_by_id(item_id)
        .filter(cart_items::Column::CartId.eq(cart_id))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    cart_items::Entity::delete_by_id(item.id)
        .exec(&ctx.db)
        .await?;

    get_cart(ctx, cart_id).await
}

pub async fn attach_cart_to_customer(
    ctx: &AppContext,
    cart_id: Uuid,
    customer_id: Uuid,
) -> Result<CartView> {
    let cart = carts::Entity::find_by_id(cart_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    if let Some(owner_id) = cart.customer_id {
        if owner_id != customer_id {
            return Err(Error::Unauthorized(
                "cart already belongs to another customer".to_string(),
            ));
        }
    }

    let mut active: carts::ActiveModel = cart.into();
    active.customer_id = Set(Some(customer_id));
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&ctx.db).await?;

    get_cart(ctx, cart_id).await
}

#[cfg(test)]
mod tests {
    use super::{line_quantity, MAX_QUANTITY};

    #[test]
    fn a_line_quantity_cannot_overflow_or_go_negative() {
        assert_eq!(line_quantity(1, 2).unwrap(), 3);
        assert_eq!(line_quantity(0, MAX_QUANTITY).unwrap(), MAX_QUANTITY);
        for (current, add) in [(1, i32::MAX), (i32::MAX, 1), (5, -3), (0, 0), (MAX_QUANTITY, 1)] {
            assert!(line_quantity(current, add).is_err(), "{current} + {add}");
        }
    }
}
