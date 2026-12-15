//! Subscriptions. The core owns the plan, the state and the renewal date; a payment plugin only
//! takes the money. Each billing cycle is an ordinary order, so reports, refunds and after-sales
//! keep working. A renewal order is created a few days before the period ends and the customer
//! pays it from the order page, like any other order.
//!
//! Plans are for digital products for now: a renewal reserves no stock.

use chrono::{DateTime, Duration, FixedOffset, Months, Utc};
use loco_rs::prelude::*;
use sea_orm::{
    ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use sea_orm::sea_query::Expr;

use crate::{
    plugins::{crypto, traits::CardToken},
    models::{
        order_items, orders, product_variants, products, subscription_orders, subscription_plans,
        subscriptions, users,
    },
    services::{
        audit::{self, AuditActor},
        catalog::AFFILIATE_PRODUCT_TYPE,
        checkout,
        email_texts::{self, Language},
        events::{self, DomainEventInput},
        mail, seo, store_settings,
    },
};

pub const INTERVALS: [&str; 3] = ["week", "month", "year"];
/// Days before the period ends that the renewal order is created and the customer is told.
const NOTICE_DAYS: i64 = 3;
/// Days after the period ends that an unpaid renewal keeps access before the subscription ends.
const GRACE_DAYS: i64 = 7;
/// Days a first payment may stay unpaid before the subscription is dropped.
const FIRST_PAYMENT_DAYS: i64 = 3;

fn add_interval(from: DateTime<FixedOffset>, interval: &str) -> DateTime<FixedOffset> {
    match interval {
        "week" => from + Duration::days(7),
        "year" => from.checked_add_months(Months::new(12)).unwrap_or(from),
        _ => from.checked_add_months(Months::new(1)).unwrap_or(from),
    }
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanInput {
    pub name: String,
    pub variant_id: Uuid,
    pub price_cents: i64,
    /// `week`, `month` or `year`.
    pub billing_interval: String,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanUpdate {
    pub name: Option<String>,
    pub price_cents: Option<i64>,
    pub is_active: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlanView {
    pub id: Uuid,
    pub name: String,
    pub variant_id: Uuid,
    pub product_title: String,
    pub price_cents: i64,
    pub billing_interval: String,
    pub is_active: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct SubscriptionView {
    /// Renewals are charged to a saved card.
    pub auto_charge: bool,
    pub id: Uuid,
    pub plan_id: Uuid,
    pub plan_name: String,
    pub customer_id: Uuid,
    pub customer_email: String,
    pub status: String,
    pub price_cents: i64,
    pub billing_interval: String,
    pub current_period_end: DateTime<FixedOffset>,
    pub cancel_at_period_end: bool,
    /// The renewal order waiting for payment, if any.
    pub open_order_id: Option<Uuid>,
    pub created_at: DateTime<FixedOffset>,
}

pub async fn plan_views(ctx: &AppContext, only_active: bool) -> Result<Vec<PlanView>> {
    let mut query = subscription_plans::Entity::find().order_by_asc(subscription_plans::Column::Name);
    if only_active {
        query = query.filter(subscription_plans::Column::IsActive.eq(true));
    }
    let plans = query.all(&ctx.db).await?;
    let mut out = Vec::with_capacity(plans.len());
    for plan in plans {
        let title = product_title(ctx, plan.variant_id).await?;
        out.push(PlanView {
            id: plan.id,
            name: plan.name,
            variant_id: plan.variant_id,
            product_title: title,
            price_cents: plan.price_cents,
            billing_interval: plan.billing_interval,
            is_active: plan.is_active,
        });
    }
    Ok(out)
}

async fn product_title(ctx: &AppContext, variant_id: Uuid) -> Result<String> {
    let Some(variant) = product_variants::Entity::find_by_id(variant_id).one(&ctx.db).await? else {
        return Ok(String::new());
    };
    Ok(products::Entity::find_by_id(variant.product_id)
        .one(&ctx.db)
        .await?
        .map(|p| format!("{} - {}", p.title, variant.title))
        .unwrap_or_default())
}

fn check_price(price_cents: i64) -> Result<()> {
    if price_cents <= 0 || price_cents > 100_000_000 {
        return Err(Error::BadRequest("price_cents must be a positive amount".to_string()));
    }
    Ok(())
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 150 {
        return Err(Error::BadRequest("name must have 1 to 150 characters".to_string()));
    }
    Ok(name.to_string())
}

pub async fn create_plan(ctx: &AppContext, input: PlanInput, actor: &AuditActor) -> Result<PlanView> {
    let name = clean_name(&input.name)?;
    check_price(input.price_cents)?;
    if !INTERVALS.contains(&input.billing_interval.as_str()) {
        return Err(Error::BadRequest("billing_interval must be week, month or year".to_string()));
    }
    let variant = product_variants::Entity::find_by_id(input.variant_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::BadRequest("variant not found".to_string()))?;
    let product = products::Entity::find_by_id(variant.product_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::BadRequest("product not found".to_string()))?;
    if product.product_type != "digital" {
        return Err(Error::BadRequest(
            "plans are for digital products: a renewal does not ship or reserve stock".to_string(),
        ));
    }
    let now = Utc::now().fixed_offset();
    let plan = subscription_plans::ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name),
        variant_id: Set(input.variant_id),
        price_cents: Set(input.price_cents),
        billing_interval: Set(input.billing_interval),
        is_active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;
    audit::record(&ctx.db, actor, "subscription_plan.create", "subscription_plan",
        plan.id.to_string(), json!({ "name": plan.name, "price_cents": plan.price_cents })).await?;
    one_plan(ctx, plan.id).await
}

async fn one_plan(ctx: &AppContext, id: Uuid) -> Result<PlanView> {
    plan_views(ctx, false)
        .await?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| Error::NotFound)
}

pub async fn update_plan(ctx: &AppContext, id: Uuid, input: PlanUpdate, actor: &AuditActor) -> Result<PlanView> {
    let plan = subscription_plans::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    let mut active: subscription_plans::ActiveModel = plan.into();
    if let Some(name) = input.name {
        active.name = Set(clean_name(&name)?);
    }
    if let Some(price) = input.price_cents {
        check_price(price)?;
        active.price_cents = Set(price);
    }
    if let Some(on) = input.is_active {
        active.is_active = Set(on);
    }
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&ctx.db).await?;
    audit::record(&ctx.db, actor, "subscription_plan.update", "subscription_plan",
        id.to_string(), json!({})).await?;
    one_plan(ctx, id).await
}

/// Creates the order of one billing cycle: an ordinary order waiting for payment.
async fn create_cycle_order<C: sea_orm::ConnectionTrait>(
    conn: &C,
    sub: &subscriptions::Model,
    plan: &subscription_plans::Model,
    customer: &users::Model,
    cycle: i32,
) -> Result<Uuid> {
    let variant = product_variants::Entity::find_by_id(plan.variant_id)
        .one(conn)
        .await?
        .ok_or_else(|| Error::BadRequest("the plan's product no longer exists".to_string()))?;
    let product = products::Entity::find_by_id(variant.product_id)
        .lock_shared()
        .one(conn)
        .await?
        .ok_or_else(|| Error::BadRequest("the plan's product no longer exists".to_string()))?;
    if product.product_type == AFFILIATE_PRODUCT_TYPE {
        return Err(Error::BadRequest("marketplace products cannot be subscribed to".to_string()));
    }
    let now = Utc::now().fixed_offset();
    // Who pays and how, as in the last cycle, so a renewal is ready to be charged.
    let last = subscription_orders::Entity::find()
        .filter(subscription_orders::Column::SubscriptionId.eq(sub.id))
        .order_by_desc(subscription_orders::Column::Cycle)
        .one(conn)
        .await?;
    let last = match last {
        Some(link) => orders::Entity::find_by_id(link.order_id).one(conn).await?,
        None => None,
    };
    let method = last.as_ref().and_then(|o| o.payment_method.clone());
    let order_id = Uuid::new_v4();
    let number = checkout::generate_order_number();
    let title = format!("{} ({})", plan.name, product.title);
    orders::ActiveModel {
        id: Set(order_id),
        order_number: Set(number.clone()),
        customer_id: Set(Some(customer.id)),
        customer_email: Set(Some(customer.email.clone())),
        status: Set("pending_payment".to_string()),
        subtotal_cents: Set(sub.price_cents),
        shipping_cents: Set(0),
        discount_cents: Set(0),
        discount_code: Set(None),
        total_cents: Set(sub.price_cents),
        installments: Set(1),
        installment_fee_cents: Set(0),
        shipping_address: Set(json!({})),
        payment_plugin_id: Set(sub.payment_plugin_id.clone()),
        customer_name: Set(last.as_ref().and_then(|o| o.customer_name.clone())),
        customer_document: Set(last.as_ref().and_then(|o| o.customer_document.clone())),
        payment_method: Set(method.clone()),
        payment_external_id: Set(None),
        external_id: Set(None),
        payment_payload: Set(method.map_or_else(|| json!({}), |m| json!({ "method": m }))),
        // No reservation: the subscription decides when an unpaid renewal ends.
        reservation_expires_at: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(conn)
    .await?;
    order_items::ActiveModel {
        id: Set(Uuid::new_v4()),
        order_id: Set(order_id),
        variant_id: Set(variant.id),
        sku_snapshot: Set(variant.sku.clone()),
        title_snapshot: Set(title.clone()),
        quantity: Set(1),
        unit_price_cents: Set(sub.price_cents),
        unit_cost_cents: Set(variant.cost_cents),
        created_at: Set(now),
    }
    .insert(conn)
    .await?;
    subscription_orders::ActiveModel {
        order_id: Set(order_id),
        subscription_id: Set(sub.id),
        cycle: Set(cycle),
        created_at: Set(now),
    }
    .insert(conn)
    .await?;
    events::publish(
        conn,
        DomainEventInput::new(
            events::ORDER_CREATED,
            "order",
            order_id,
            json!({
                "id": order_id,
                "order_number": number,
                "customer_id": customer.id,
                "status": "pending_payment",
                "subtotal_cents": sub.price_cents,
                "shipping_cents": 0,
                "discount_cents": 0,
                "total_cents": sub.price_cents,
                "subscription_id": sub.id,
                "renewal": cycle > 1,
                "items": [{ "variant_id": variant.id, "sku": variant.sku, "title": title,
                            "quantity": 1, "unit_price_cents": sub.price_cents }],
                "created_at": now.to_rfc3339(),
            }),
        ),
    )
    .await?;
    Ok(order_id)
}

pub struct Started {
    pub subscription_id: Uuid,
    pub order_id: Uuid,
}

/// A customer subscribes: the subscription waits for its first payment.
pub async fn subscribe(
    ctx: &AppContext,
    customer: &users::Model,
    plan_id: Uuid,
    payment_plugin_id: Option<String>,
    actor: &AuditActor,
) -> Result<Started> {
    let plan = subscription_plans::Entity::find_by_id(plan_id)
        .one(&ctx.db)
        .await?
        .filter(|p| p.is_active)
        .ok_or_else(|| Error::BadRequest("plan not found".to_string()))?;
    let already = subscriptions::Entity::find()
        .filter(subscriptions::Column::CustomerId.eq(customer.id))
        .filter(subscriptions::Column::PlanId.eq(plan.id))
        .filter(subscriptions::Column::Status.ne("canceled"))
        .one(&ctx.db)
        .await?;
    if already.is_some() {
        return Err(Error::BadRequest("you already have this subscription".to_string()));
    }
    let now = Utc::now().fixed_offset();
    let txn = ctx.db.begin().await?;
    let sub = subscriptions::ActiveModel {
        id: Set(Uuid::new_v4()),
        plan_id: Set(plan.id),
        customer_id: Set(customer.id),
        status: Set("pending".to_string()),
        price_cents: Set(plan.price_cents),
        billing_interval: Set(plan.billing_interval.clone()),
        payment_plugin_id: Set(payment_plugin_id),
        current_period_end: Set(now),
        cancel_at_period_end: Set(false),
        canceled_at: Set(None),
        paused_at: Set(None),
        saved_card_encrypted: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&txn)
    .await?;
    let order_id = create_cycle_order(&txn, &sub, &plan, customer, 1).await?;
    audit::record(&txn, actor, "subscription.create", "subscription", sub.id.to_string(),
        json!({ "plan": plan.name, "price_cents": sub.price_cents })).await?;
    txn.commit().await?;
    Ok(Started { subscription_id: sub.id, order_id })
}

/// A subscription order was paid: the first payment starts the subscription, later ones renew it.
pub async fn on_order_paid(ctx: &AppContext, order_id: Uuid) -> Result<()> {
    let Some(link) = subscription_orders::Entity::find_by_id(order_id).one(&ctx.db).await? else {
        return Ok(());
    };
    let Some(sub) = subscriptions::Entity::find_by_id(link.subscription_id).one(&ctx.db).await? else {
        return Ok(());
    };
    if matches!(sub.status.as_str(), "canceled" | "paused") {
        return Ok(());
    }
    let now = Utc::now().fixed_offset();
    let first = sub.status == "pending";
    let from = if first { now } else { sub.current_period_end.max(now - Duration::days(1)) };
    let next = add_interval(from, &sub.billing_interval);
    let mut active: subscriptions::ActiveModel = sub.clone().into();
    active.status = Set("active".to_string());
    active.current_period_end = Set(next);
    active.updated_at = Set(now);
    active.update(&ctx.db).await?;
    events::publish(
        &ctx.db,
        DomainEventInput::new(
            if first { events::SUBSCRIPTION_CREATED } else { events::SUBSCRIPTION_RENEWED },
            "subscription",
            sub.id,
            json!({ "subscription_id": sub.id, "customer_id": sub.customer_id, "order_id": order_id,
                    "cycle": link.cycle, "current_period_end": next.to_rfc3339() }),
        ),
    )
    .await?;
    Ok(())
}

async fn open_order(ctx: &AppContext, subscription_id: Uuid) -> Result<Option<orders::Model>> {
    let links = subscription_orders::Entity::find()
        .filter(subscription_orders::Column::SubscriptionId.eq(subscription_id))
        .all(&ctx.db)
        .await?;
    if links.is_empty() {
        return Ok(None);
    }
    Ok(orders::Entity::find()
        .filter(orders::Column::Id.is_in(links.iter().map(|l| l.order_id)))
        .filter(orders::Column::Status.eq("pending_payment"))
        .order_by_desc(orders::Column::CreatedAt)
        .one(&ctx.db)
        .await?)
}

async fn close_open_order(ctx: &AppContext, subscription_id: Uuid, why: &str) {
    if let Ok(Some(order)) = open_order(ctx, subscription_id).await {
        let _ = checkout::cancel_pending_order(ctx, order.id, why, &AuditActor::system("subscriptions")).await;
    }
}

async fn tell(ctx: &AppContext, customer_id: Uuid, kind: &str, plan_name: &str) {
    let Ok(true) = mail::is_configured(ctx).await else { return };
    let Ok(Some(user)) = users::Entity::find_by_id(customer_id).one(&ctx.db).await else { return };
    let Ok(store) = store_settings::get_settings(ctx).await else { return };
    let language = Language::from_locale(&store.default_locale);
    let email = email_texts::subscription_message(language, &store.store_name, &user.email, kind, plan_name);
    let _ = mail::enqueue(&ctx.db, email).await;
}

/// The notice of a renewal, in place of the "order received" of an ordinary purchase.
async fn tell_renewal(
    ctx: &AppContext,
    sub: &subscriptions::Model,
    customer: &users::Model,
    plan_name: &str,
    order_id: Uuid,
) {
    let Ok(true) = mail::is_configured(ctx).await else { return };
    let Ok(store) = store_settings::get_settings(ctx).await else { return };
    let language = Language::from_locale(&store.default_locale);
    let vars = vec![
        ("plan", plan_name.to_string()),
        ("amount", email_texts::format_amount(language, &store.default_currency, sub.price_cents)),
        ("date", email_texts::format_day(language, sub.current_period_end.date_naive())),
        ("payment", email_texts::renewal_payment(language, sub.saved_card_encrypted.is_some())),
        ("order_link", format!("{}/orders/{order_id}", seo::public_url(ctx))),
    ];
    let email = email_texts::renewal_message(language, &store.store_name, &customer.email, vars);
    let _ = mail::enqueue(&ctx.db, email).await;
}

async fn publish(ctx: &AppContext, ty: &'static str, sub: &subscriptions::Model) -> Result<()> {
    events::publish(
        &ctx.db,
        DomainEventInput::new(
            ty,
            "subscription",
            sub.id,
            json!({ "subscription_id": sub.id, "customer_id": sub.customer_id, "status": sub.status }),
        ),
    )
    .await?;
    Ok(())
}

async fn set_status(ctx: &AppContext, sub: &subscriptions::Model, status: &str) -> Result<subscriptions::Model> {
    let now = Utc::now().fixed_offset();
    let mut active: subscriptions::ActiveModel = sub.clone().into();
    active.status = Set(status.to_string());
    match status {
        "canceled" => {
            active.canceled_at = Set(Some(now));
            active.saved_card_encrypted = Set(None);
        }
        "paused" => active.paused_at = Set(Some(now)),
        "active" => active.paused_at = Set(None),
        _ => {}
    }
    active.updated_at = Set(now);
    Ok(active.update(&ctx.db).await?)
}

/// The subscription an order belongs to, if any.
pub async fn of_order(ctx: &AppContext, order_id: Uuid) -> Result<Option<Uuid>> {
    Ok(subscription_orders::Entity::find_by_id(order_id)
        .one(&ctx.db)
        .await?
        .map(|link| link.subscription_id))
}

/// Keeps the gateway's token, encrypted, with the IP address the customer agreed from (gateways ask
/// for it on each charge).
pub async fn save_card(
    ctx: &AppContext,
    order_id: Uuid,
    plugin: &str,
    token: &CardToken,
    remote_ip: Option<String>,
) -> Result<()> {
    let Some(id) = of_order(ctx, order_id).await? else { return Ok(()) };
    let saved = crypto::encrypt_config(&json!({ "token": token.0, "remote_ip": remote_ip }))?;
    subscriptions::Entity::update_many()
        .col_expr(subscriptions::Column::SavedCardEncrypted, Expr::value(saved))
        .col_expr(subscriptions::Column::PaymentPluginId, Expr::value(plugin.to_string()))
        .filter(subscriptions::Column::Id.eq(id))
        .filter(subscriptions::Column::Status.ne("canceled"))
        .exec(&ctx.db)
        .await?;
    Ok(())
}

async fn charge_renewal(
    ctx: &AppContext,
    sub: &subscriptions::Model,
    order: orders::Model,
) -> Result<()> {
    let saved = crypto::decrypt_config(sub.saved_card_encrypted.as_deref().unwrap_or_default())?;
    let Some(token) = saved["token"].as_str() else { return Ok(()) };
    let ip = saved["remote_ip"].as_str().map(String::from);
    checkout::charge_saved_card(ctx, order, CardToken(token.to_string()), ip).await
}

/// One pass of the renewal worker. Returns how many subscriptions changed.
pub async fn tick(ctx: &AppContext) -> Result<u64> {
    let now = Utc::now().fixed_offset();
    let mut changed = 0u64;
    let live = subscriptions::Entity::find()
        .filter(subscriptions::Column::Status.is_in(["pending", "active", "past_due"]))
        .all(&ctx.db)
        .await?;
    for sub in live {
        let plan = subscription_plans::Entity::find_by_id(sub.plan_id).one(&ctx.db).await?;
        let plan_name = plan.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        match sub.status.as_str() {
            "pending" if sub.created_at + Duration::days(FIRST_PAYMENT_DAYS) <= now => {
                close_open_order(ctx, sub.id, "subscription_not_paid").await;
                set_status(ctx, &sub, "canceled").await?;
                changed += 1;
            }
            "active" => {
                if sub.cancel_at_period_end && sub.current_period_end <= now {
                    let done = set_status(ctx, &sub, "canceled").await?;
                    publish(ctx, events::SUBSCRIPTION_CANCELED, &done).await?;
                    tell(ctx, sub.customer_id, "canceled", &plan_name).await;
                    changed += 1;
                } else if !sub.cancel_at_period_end && sub.current_period_end <= now + Duration::days(NOTICE_DAYS) {
                    let open = open_order(ctx, sub.id).await?;
                    match open {
                        None => {
                            if let (Some(plan), Some(customer)) = (
                                plan,
                                users::Entity::find_by_id(sub.customer_id).one(&ctx.db).await?,
                            ) {
                                let cycle = subscription_orders::Entity::find()
                                    .filter(subscription_orders::Column::SubscriptionId.eq(sub.id))
                                    .all(&ctx.db)
                                    .await?
                                    .len() as i32
                                    + 1;
                                let order_id =
                                    create_cycle_order(&ctx.db, &sub, &plan, &customer, cycle).await?;
                                tell_renewal(ctx, &sub, &customer, &plan.name, order_id).await;
                                changed += 1;
                            }
                        }
                        // A saved card is charged a day early, so the answer arrives in time.
                        Some(order)
                            if sub.saved_card_encrypted.is_some()
                                && order.payment_external_id.is_none()
                                && order.payment_payload.get("auto_charge").is_none()
                                && sub.current_period_end - Duration::days(1) <= now =>
                        {
                            if let Err(err) = charge_renewal(ctx, &sub, order).await {
                                tracing::error!(subscription = %sub.id, error = %err, "renewal charge failed");
                            }
                            changed += 1;
                        }
                        Some(_) if sub.current_period_end <= now => {
                            let late = set_status(ctx, &sub, "past_due").await?;
                            publish(ctx, events::SUBSCRIPTION_PAST_DUE, &late).await?;
                            tell(ctx, sub.customer_id, "past_due", &plan_name).await;
                            changed += 1;
                        }
                        Some(_) => {}
                    }
                }
            }
            "past_due" if sub.current_period_end + Duration::days(GRACE_DAYS) <= now => {
                close_open_order(ctx, sub.id, "subscription_not_paid").await;
                let done = set_status(ctx, &sub, "canceled").await?;
                publish(ctx, events::SUBSCRIPTION_CANCELED, &done).await?;
                tell(ctx, sub.customer_id, "suspended", &plan_name).await;
                changed += 1;
            }
            _ => {}
        }
    }
    Ok(changed)
}

#[derive(Clone, Copy, Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    /// Ends the subscription when the paid period is over.
    CancelAtPeriodEnd,
    /// Ends it now.
    CancelNow,
    /// Undo a pending cancel at the end of the period.
    KeepSubscription,
}

/// Pause, resume or cancel. `owner` is the customer asking, or `None` for the store.
pub async fn act(
    ctx: &AppContext,
    id: Uuid,
    owner: Option<Uuid>,
    action: Action,
    actor: &AuditActor,
) -> Result<SubscriptionView> {
    let sub = subscriptions::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .filter(|s| owner.is_none_or(|o| o == s.customer_id))
        .ok_or_else(|| Error::NotFound)?;
    if sub.status == "canceled" {
        return Err(Error::BadRequest("this subscription is canceled".to_string()));
    }
    let now = Utc::now().fixed_offset();
    match action {
        Action::Pause => {
            if sub.status != "active" {
                return Err(Error::BadRequest("only an active subscription can be paused".to_string()));
            }
            close_open_order(ctx, sub.id, "subscription_paused").await;
            set_status(ctx, &sub, "paused").await?;
        }
        Action::Resume => {
            if sub.status != "paused" {
                return Err(Error::BadRequest("the subscription is not paused".to_string()));
            }
            // The paused time is not billed: the next period starts now, paid by a new order.
            let mut active: subscriptions::ActiveModel = sub.clone().into();
            active.status = Set("active".to_string());
            active.paused_at = Set(None);
            active.current_period_end = Set(now);
            active.updated_at = Set(now);
            active.update(&ctx.db).await?;
        }
        Action::CancelAtPeriodEnd | Action::KeepSubscription => {
            let mut active: subscriptions::ActiveModel = sub.clone().into();
            active.cancel_at_period_end = Set(matches!(action, Action::CancelAtPeriodEnd));
            active.updated_at = Set(now);
            active.update(&ctx.db).await?;
            if matches!(action, Action::CancelAtPeriodEnd) {
                close_open_order(ctx, sub.id, "subscription_canceled").await;
            }
        }
        Action::CancelNow => {
            close_open_order(ctx, sub.id, "subscription_canceled").await;
            let done = set_status(ctx, &sub, "canceled").await?;
            publish(ctx, events::SUBSCRIPTION_CANCELED, &done).await?;
        }
    }
    audit::record(&ctx.db, actor, "subscription.update", "subscription", id.to_string(),
        json!({ "action": format!("{action:?}") })).await?;
    view(ctx, id).await
}

pub async fn view(ctx: &AppContext, id: Uuid) -> Result<SubscriptionView> {
    let sub = subscriptions::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    Ok(build_views(ctx, vec![sub]).await?.remove(0))
}

async fn build_views(ctx: &AppContext, subs: Vec<subscriptions::Model>) -> Result<Vec<SubscriptionView>> {
    let mut out = Vec::with_capacity(subs.len());
    for sub in subs {
        let plan = subscription_plans::Entity::find_by_id(sub.plan_id).one(&ctx.db).await?;
        let email = users::Entity::find_by_id(sub.customer_id)
            .one(&ctx.db)
            .await?
            .map(|u| u.email)
            .unwrap_or_default();
        let open = open_order(ctx, sub.id).await?.map(|o| o.id);
        out.push(SubscriptionView {
            id: sub.id,
            plan_id: sub.plan_id,
            auto_charge: sub.saved_card_encrypted.is_some(),
            plan_name: plan.map(|p| p.name).unwrap_or_default(),
            customer_id: sub.customer_id,
            customer_email: email,
            status: sub.status,
            price_cents: sub.price_cents,
            billing_interval: sub.billing_interval,
            current_period_end: sub.current_period_end,
            cancel_at_period_end: sub.cancel_at_period_end,
            open_order_id: open,
            created_at: sub.created_at,
        });
    }
    Ok(out)
}

pub async fn list(ctx: &AppContext, customer: Option<Uuid>, status: Option<String>) -> Result<Vec<SubscriptionView>> {
    let mut query = subscriptions::Entity::find().order_by_desc(subscriptions::Column::CreatedAt);
    if let Some(c) = customer {
        query = query.filter(subscriptions::Column::CustomerId.eq(c));
    }
    if let Some(s) = status.filter(|s| !s.is_empty()) {
        query = query.filter(subscriptions::Column::Status.eq(s));
    }
    let rows = query.limit(200).all(&ctx.db).await?;
    build_views(ctx, rows).await
}

/// Reacts to payments: the first payment starts a subscription, the next ones renew it.
pub struct SubscriptionSubscriber {
    pub ctx: AppContext,
}

#[async_trait::async_trait]
impl events::EventSubscriber for SubscriptionSubscriber {
    fn kind(&self) -> &'static str {
        "subscriptions"
    }

    async fn on_event(
        &self,
        _txn: &sea_orm::DatabaseTransaction,
        event: &crate::models::domain_events::Model,
    ) -> Result<u64> {
        if event.event_type != events::ORDER_PAID {
            return Ok(0);
        }
        on_order_paid(&self.ctx, event.entity_id).await?;
        Ok(1)
    }
}

/// Does the order belong to a subscription that no longer gives access?
pub async fn blocks_access(ctx: &AppContext, order_id: Uuid) -> Result<bool> {
    let Some(link) = subscription_orders::Entity::find_by_id(order_id).one(&ctx.db).await? else {
        return Ok(false);
    };
    let sub = subscriptions::Entity::find_by_id(link.subscription_id).one(&ctx.db).await?;
    Ok(!sub.is_some_and(|s| matches!(s.status.as_str(), "active" | "past_due")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(y: i32, m: u32, d: u32) -> DateTime<FixedOffset> {
        Utc.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap().fixed_offset()
    }

    #[test]
    fn intervals_add_the_right_time() {
        assert_eq!(add_interval(at(2026, 1, 1), "week"), at(2026, 1, 8));
        assert_eq!(add_interval(at(2026, 1, 31), "month"), at(2026, 2, 28));
        assert_eq!(add_interval(at(2026, 3, 15), "month"), at(2026, 4, 15));
        assert_eq!(add_interval(at(2026, 2, 28), "year"), at(2027, 2, 28));
    }
}
