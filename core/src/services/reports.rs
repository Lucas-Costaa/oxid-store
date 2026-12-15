//! Numbers and warnings for the Admin dashboard, from what the store already records.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Utc};
use loco_rs::prelude::*;
use sea_orm::{
    sea_query::OnConflict, ColumnTrait, ConnectionTrait, DatabaseBackend, EntityTrait,
    QueryFilter, Set, Statement, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    models::{
        alert_dismissals, email_outbox, order_items, orders, product_variants, products, refunds,
        store_settings, users,
    },
    services::{
        email_texts::{self, Language},
        mail, seo,
    },
};

/// Statuses of an order whose money came in. A canceled order is out, and so is its refund.
const SOLD: [&str; 5] = ["paid", "processing", "shipped", "delivered", "returned"];
/// Stock that lasts less than this, at the pace of the last 30 days, is running out.
const SHORT_DAYS: i64 = 14;
const LIST: usize = 8;
const MARGIN_LIST: usize = 20;

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ReportQuery {
    /// Length of the period in days, 1 to 365. Default 30.
    pub days: Option<i64>,
    /// Minutes from UTC of whoever reads the report, so a day starts at their midnight.
    pub tz_offset: Option<i32>,
}

#[derive(Debug, Default, Serialize)]
pub struct Totals {
    /// Paid orders minus what was refunded of them, by order date.
    pub net_revenue_cents: i64,
    pub refunded_cents: i64,
    pub paid_orders: u64,
    /// Orders placed, paid or not.
    pub orders: u64,
    pub average_ticket_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct Day {
    pub date: String,
    pub revenue_cents: i64,
    pub orders: u64,
}

#[derive(Debug, Serialize)]
pub struct Ranked {
    pub name: String,
    pub quantity: i64,
    pub revenue_cents: i64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ProductMargin {
    pub product_id: Uuid,
    pub title: String,
    pub units: i64,
    pub revenue_cents: i64,
    pub cost_cents: i64,
    pub margin_cents: i64,
    pub margin_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct SalesReport {
    pub days: i64,
    pub current: Totals,
    /// The period of the same length just before.
    pub previous: Totals,
    pub daily: Vec<Day>,
    pub top_products: Vec<Ranked>,
    pub payment_methods: Vec<Ranked>,
    pub new_customers: u64,
    pub returning_customers: u64,
    pub products_margin: Vec<ProductMargin>,
    /// Sold units excluded from margin because no unit cost was recorded on the item.
    pub items_without_cost: i64,
}

fn totals(rows: &[&orders::Model], refunded: &HashMap<Uuid, i64>) -> Totals {
    let sold: Vec<_> = rows
        .iter()
        .filter(|o| SOLD.contains(&o.status.as_str()))
        .collect();
    let gross: i64 = sold.iter().map(|o| o.total_cents).sum();
    let back: i64 = sold.iter().filter_map(|o| refunded.get(&o.id)).sum();
    let paid_orders = sold.len() as u64;
    Totals {
        net_revenue_cents: gross - back,
        refunded_cents: back,
        paid_orders,
        orders: rows.len() as u64,
        average_ticket_cents: if paid_orders == 0 {
            0
        } else {
            gross / paid_orders as i64
        },
    }
}

async fn refunded_by_order(ctx: &AppContext, ids: Vec<Uuid>) -> Result<HashMap<Uuid, i64>> {
    let mut out = HashMap::new();
    for refund in refunds::Entity::find()
        .filter(refunds::Column::OrderId.is_in(ids))
        .filter(refunds::Column::Status.eq("completed"))
        .all(&ctx.db)
        .await?
    {
        *out.entry(refund.order_id).or_insert(0) += refund.amount_cents;
    }
    Ok(out)
}

fn buyer(order: &orders::Model) -> Option<String> {
    order.customer_id.map(|id| id.to_string()).or_else(|| {
        order
            .customer_email
            .as_ref()
            .map(|e| e.trim().to_lowercase())
    })
}

pub async fn sales(ctx: &AppContext, query: ReportQuery) -> Result<SalesReport> {
    let days = query.days.unwrap_or(30).clamp(1, 365);
    let offset = FixedOffset::east_opt(query.tz_offset.unwrap_or(0).clamp(-840, 840) * 60)
        .ok_or_else(|| Error::BadRequest("invalid tz_offset".to_string()))?;
    let today = Utc::now().with_timezone(&offset).date_naive();
    let midnight = |date: chrono::NaiveDate| -> DateTime<FixedOffset> {
        let utc = date.and_time(chrono::NaiveTime::MIN)
            - Duration::seconds(offset.local_minus_utc().into());
        utc.and_utc().fixed_offset()
    };
    let first = today - Duration::days(days - 1);
    let start = midnight(first);
    let before = midnight(first - Duration::days(days));

    let rows = orders::Entity::find()
        .filter(orders::Column::CreatedAt.gte(before))
        .all(&ctx.db)
        .await?;
    let refunded = refunded_by_order(ctx, rows.iter().map(|o| o.id).collect()).await?;
    let (current, previous): (Vec<_>, Vec<_>) = rows.iter().partition(|o| o.created_at >= start);
    let sold: Vec<&orders::Model> = current
        .iter()
        .copied()
        .filter(|o| SOLD.contains(&o.status.as_str()))
        .collect();

    let mut daily: BTreeMap<chrono::NaiveDate, (i64, u64)> = (0..days)
        .map(|i| (first + Duration::days(i), (0, 0)))
        .collect();
    let mut methods: HashMap<String, (i64, i64)> = HashMap::new();
    for order in &sold {
        let net = order.total_cents - refunded.get(&order.id).copied().unwrap_or(0);
        if let Some(day) = daily.get_mut(&order.created_at.with_timezone(&offset).date_naive()) {
            day.0 += net;
            day.1 += 1;
        }
        let method = order
            .payment_method
            .clone()
            .or_else(|| order.payment_plugin_id.clone())
            .unwrap_or_default();
        let entry = methods.entry(method).or_default();
        entry.0 += 1;
        entry.1 += net;
    }

    let sold_items = order_items::Entity::find()
        .filter(order_items::Column::OrderId.is_in(sold.iter().map(|o| o.id)))
        .all(&ctx.db)
        .await?;

    let mut products_sold: HashMap<String, (i64, i64)> = HashMap::new();
    for item in &sold_items {
        let entry = products_sold.entry(item.title_snapshot.clone()).or_default();
        entry.0 += i64::from(item.quantity);
        entry.1 += item.unit_price_cents * i64::from(item.quantity);
    }

    let variant_ids: HashSet<Uuid> = sold_items.iter().map(|i| i.variant_id).collect();
    let variant_to_product: HashMap<Uuid, Uuid> = if variant_ids.is_empty() {
        HashMap::new()
    } else {
        product_variants::Entity::find()
            .filter(product_variants::Column::Id.is_in(variant_ids))
            .all(&ctx.db)
            .await?
            .into_iter()
            .map(|v| (v.id, v.product_id))
            .collect()
    };
    let product_ids: HashSet<Uuid> = variant_to_product.values().copied().collect();
    let product_titles: HashMap<Uuid, String> = if product_ids.is_empty() {
        HashMap::new()
    } else {
        products::Entity::find()
            .filter(products::Column::Id.is_in(product_ids))
            .all(&ctx.db)
            .await?
            .into_iter()
            .map(|p| (p.id, p.title))
            .collect()
    };
    let (products_margin, items_without_cost) = compute_products_margin(sold_items.iter().map(|item| {
        let product_id = variant_to_product
            .get(&item.variant_id)
            .copied()
            .unwrap_or(item.variant_id);
        let title = product_titles
            .get(&product_id)
            .cloned()
            .unwrap_or_else(|| item.title_snapshot.clone());
        MarginInput {
            product_id,
            title,
            quantity: i64::from(item.quantity),
            unit_price_cents: item.unit_price_cents,
            unit_cost_cents: item.unit_cost_cents,
        }
    }));

    let buyers: HashSet<String> = sold.iter().filter_map(|o| buyer(o)).collect();
    let earlier: HashSet<String> = orders::Entity::find()
        .filter(orders::Column::CreatedAt.lt(start))
        .filter(orders::Column::Status.is_in(SOLD))
        .all(&ctx.db)
        .await?
        .iter()
        .filter_map(buyer)
        .collect();
    let returning = buyers.intersection(&earlier).count() as u64;

    Ok(SalesReport {
        days,
        current: totals(&current, &refunded),
        previous: totals(&previous, &refunded),
        daily: daily
            .into_iter()
            .map(|(date, (revenue_cents, orders))| Day {
                date: date.to_string(),
                revenue_cents,
                orders,
            })
            .collect(),
        top_products: ranked(products_sold),
        payment_methods: ranked(methods),
        new_customers: buyers.len() as u64 - returning,
        returning_customers: returning,
        products_margin,
        items_without_cost,
    })
}

struct MarginInput {
    product_id: Uuid,
    title: String,
    quantity: i64,
    unit_price_cents: i64,
    unit_cost_cents: Option<i64>,
}

/// Computes per-product gross margin from sold items with a recorded unit cost, returning the top
/// products ordered by margin descending and the total units skipped for lacking a cost.
fn compute_products_margin(
    items: impl IntoIterator<Item = MarginInput>,
) -> (Vec<ProductMargin>, i64) {
    let mut by_product: HashMap<Uuid, (String, i64, i64, i64)> = HashMap::new();
    let mut without_cost: i64 = 0;

    for item in items {
        let Some(unit_cost) = item.unit_cost_cents else {
            without_cost += item.quantity;
            continue;
        };
        let entry = by_product
            .entry(item.product_id)
            .or_insert_with(|| (item.title.clone(), 0, 0, 0));
        entry.1 += item.quantity;
        entry.2 += item.unit_price_cents * item.quantity;
        entry.3 += unit_cost * item.quantity;
    }

    let mut list: Vec<ProductMargin> = by_product
        .into_iter()
        .map(|(product_id, (title, units, revenue_cents, cost_cents))| {
            let margin_cents = revenue_cents - cost_cents;
            let margin_pct = (revenue_cents > 0)
                .then(|| ((margin_cents as f64 / revenue_cents as f64) * 1000.0).round() / 10.0);
            ProductMargin {
                product_id,
                title,
                units,
                revenue_cents,
                cost_cents,
                margin_cents,
                margin_pct,
            }
        })
        .collect();
    list.sort_by(|a, b| {
        b.margin_cents
            .cmp(&a.margin_cents)
            .then_with(|| a.title.cmp(&b.title))
    });
    list.truncate(MARGIN_LIST);
    (list, without_cost)
}

fn ranked(map: HashMap<String, (i64, i64)>) -> Vec<Ranked> {
    let mut list: Vec<Ranked> = map
        .into_iter()
        .map(|(name, (quantity, revenue_cents))| Ranked {
            name,
            quantity,
            revenue_cents,
        })
        .collect();
    list.sort_by(|a, b| {
        b.revenue_cents
            .cmp(&a.revenue_cents)
            .then_with(|| a.name.cmp(&b.name))
    });
    list.truncate(LIST);
    list
}

#[derive(Debug, Serialize)]
pub struct Alert {
    /// `out_of_stock`, `running_out`, `paid_waiting`, `refunds_open`, `email_failing`, `license_keys_out` or `sales_drop`.
    pub kind: &'static str,
    /// `critical` or `warning`.
    pub severity: &'static str,
    pub count: u64,
    /// A few names or numbers to recognize what it is about.
    pub examples: Vec<String>,
    /// Everything it covers; send it back to dismiss the alert.
    pub keys: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DismissInput {
    pub kind: String,
    pub keys: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct StockRow {
    pub product_id: Uuid,
    pub name: String,
    pub sku: String,
    pub available: i32,
    pub sold_30d: i64,
    /// How long it lasts at that pace; absent when nothing sold.
    pub days_left: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Health {
    pub alerts: Vec<Alert>,
    /// Sold out or running out, the most urgent first.
    pub restock: Vec<StockRow>,
    /// In stock with no sale in 30 days.
    pub idle: Vec<StockRow>,
    /// Units in stock at their cost, for the variants that have one.
    pub stock_cost_cents: i64,
}

fn days_left(available: i32, sold_30d: i64) -> Option<i64> {
    (sold_30d > 0).then(|| i64::from(available.max(0)) * 30 / sold_30d)
}

/// `items` are (what identifies it, how to name it).
fn alert(
    kind: &'static str,
    severity: &'static str,
    items: Vec<(String, String)>,
) -> Option<Alert> {
    (!items.is_empty()).then(|| Alert {
        kind,
        severity,
        count: items.len() as u64,
        examples: items
            .iter()
            .map(|(_, name)| name.clone())
            .filter(|name| !name.is_empty())
            .take(3)
            .collect(),
        keys: items.into_iter().map(|(key, _)| key).collect(),
    })
}

/// Dismissed while it brings nothing that was not there at the time.
fn dismissed(alert: &Alert, before: &HashSet<String>) -> bool {
    alert.keys.iter().all(|key| before.contains(key))
}

pub async fn dismiss(ctx: &AppContext, input: DismissInput) -> Result<()> {
    const KINDS: [&str; 7] = [
        "out_of_stock",
        "running_out",
        "paid_waiting",
        "refunds_open",
        "email_failing",
        "license_keys_out",
        "sales_drop",
    ];
    if !KINDS.contains(&input.kind.as_str()) || input.keys.len() > 5000 {
        return Err(Error::BadRequest("unknown alert".to_string()));
    }
    alert_dismissals::Entity::insert(alert_dismissals::ActiveModel {
        kind: Set(input.kind),
        keys: Set(serde_json::json!(input.keys)),
        dismissed_at: Set(Utc::now().fixed_offset()),
    })
    .on_conflict(
        OnConflict::column(alert_dismissals::Column::Kind)
            .update_columns([
                alert_dismissals::Column::Keys,
                alert_dismissals::Column::DismissedAt,
            ])
            .to_owned(),
    )
    .exec(&ctx.db)
    .await?;
    Ok(())
}

/// A fall worth a warning: half or less of a week that had a few sales.
fn dropped(last_week: &Totals, week_before: &Totals) -> bool {
    week_before.paid_orders >= 5 && last_week.net_revenue_cents * 2 <= week_before.net_revenue_cents
}

pub async fn health(ctx: &AppContext) -> Result<Health> {
    let now = Utc::now().fixed_offset();
    let month = orders::Entity::find()
        .filter(orders::Column::CreatedAt.gte(now - Duration::days(30)))
        .filter(orders::Column::Status.is_in(SOLD))
        .all(&ctx.db)
        .await?;
    let mut sold: HashMap<Uuid, i64> = HashMap::new();
    for item in order_items::Entity::find()
        .filter(order_items::Column::OrderId.is_in(month.iter().map(|o| o.id)))
        .all(&ctx.db)
        .await?
    {
        *sold.entry(item.variant_id).or_insert(0) += i64::from(item.quantity);
    }

    // Only what is on sale and has a physical stock to run out of.
    let on_sale: HashMap<Uuid, products::Model> = products::Entity::find()
        .filter(products::Column::Status.eq("active"))
        .filter(products::Column::ProductType.eq("physical"))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let mut restock = Vec::new();
    let mut idle = Vec::new();
    let mut stock_cost_cents = 0;
    for variant in product_variants::Entity::find()
        .filter(product_variants::Column::ProductId.is_in(on_sale.keys().copied()))
        .all(&ctx.db)
        .await?
    {
        let Some(product) = on_sale.get(&variant.product_id) else {
            continue;
        };
        let available = variant.available_stock();
        stock_cost_cents +=
            variant.cost_cents.unwrap_or(0) * i64::from(variant.stock_quantity.max(0));
        let sold_30d = sold.get(&variant.id).copied().unwrap_or(0);
        let row = StockRow {
            product_id: product.id,
            name: format!("{} · {}", product.title, variant.title),
            sku: variant.sku.clone(),
            available,
            sold_30d,
            days_left: days_left(available, sold_30d),
        };
        if available <= 0 || row.days_left.is_some_and(|d| d < SHORT_DAYS) {
            restock.push(row);
        } else if sold_30d == 0 {
            idle.push(row);
        }
    }
    restock.sort_by_key(|r| (r.available > 0, r.days_left, -r.sold_30d));
    idle.sort_by_key(|r| -i64::from(r.available));

    let waiting: Vec<(String, String)> = orders::Entity::find()
        .filter(orders::Column::Status.eq("paid"))
        .filter(orders::Column::UpdatedAt.lt(now - Duration::days(2)))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|o| (o.order_number.clone(), o.order_number))
        .collect();
    let open_refunds = refunds::Entity::find()
        .filter(refunds::Column::Status.is_in(["pending", "failed"]))
        .filter(refunds::Column::CreatedAt.gte(now - Duration::days(30)))
        .all(&ctx.db)
        .await?;
    let numbers: HashMap<Uuid, String> = orders::Entity::find()
        .filter(orders::Column::Id.is_in(open_refunds.iter().map(|r| r.order_id)))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|o| (o.id, o.order_number))
        .collect();
    let refunded_orders: Vec<(String, String)> = open_refunds
        .iter()
        .map(|r| {
            let number = numbers.get(&r.order_id).cloned().unwrap_or_default();
            (r.id.to_string(), number)
        })
        .collect();
    let failing: Vec<(String, String)> = email_outbox::Entity::find()
        .filter(email_outbox::Column::SentAt.is_null())
        .filter(email_outbox::Column::LastError.is_not_null())
        .filter(email_outbox::Column::CreatedAt.gte(now - Duration::days(7)))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|m| {
            let reason: String = m.last_error.unwrap_or_default().chars().take(200).collect();
            let name = format!("{} → {}: {reason}", m.subject, m.recipient);
            (m.id.to_string(), name)
        })
        .collect();

    let (out, short): (Vec<&StockRow>, Vec<&StockRow>) =
        restock.iter().partition(|r| r.available <= 0);
    let names = |rows: Vec<&StockRow>| {
        rows.into_iter()
            .map(|r| (r.sku.clone(), r.name.clone()))
            .collect()
    };
    let license_out = crate::services::license_keys::products_with_shortages(ctx).await?;
    let mut alerts: Vec<Alert> = [
        alert("out_of_stock", "critical", names(out)),
        alert("license_keys_out", "critical", license_out),
        alert("refunds_open", "critical", refunded_orders),
        alert("email_failing", "critical", failing),
        alert("paid_waiting", "warning", waiting),
        alert("running_out", "warning", names(short)),
    ]
    .into_iter()
    .flatten()
    .collect();

    let week_ago = now - Duration::days(7);
    let fortnight = orders::Entity::find()
        .filter(orders::Column::CreatedAt.gte(now - Duration::days(14)))
        .all(&ctx.db)
        .await?;
    let refunded = refunded_by_order(ctx, fortnight.iter().map(|o| o.id).collect()).await?;
    let (last, before): (Vec<_>, Vec<_>) = fortnight.iter().partition(|o| o.created_at >= week_ago);
    if dropped(&totals(&last, &refunded), &totals(&before, &refunded)) {
        // One key per calendar week, so dismissing it does not silence next week's.
        let week = now.iso_week();
        let key = format!("{}-{}", week.year(), week.week());
        alerts.extend(alert("sales_drop", "warning", vec![(key, String::new())]));
    }

    let seen: HashMap<String, HashSet<String>> = alert_dismissals::Entity::find()
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|d| {
            let keys = serde_json::from_value(d.keys).unwrap_or_default();
            (d.kind, keys)
        })
        .collect();
    alerts.retain(|a| !seen.get(a.kind).is_some_and(|keys| dismissed(a, keys)));

    restock.truncate(20);
    idle.truncate(20);
    Ok(Health {
        alerts,
        restock,
        idle,
        stock_cost_cents,
    })
}

/// Decides whether the daily urgent-alerts e-mail should be queued today.
fn should_send_digest(
    enabled: bool,
    today: NaiveDate,
    sent_on: Option<NaiveDate>,
    has_urgent: bool,
) -> bool {
    enabled && has_urgent && sent_on != Some(today)
}

async fn store_today(db: &DatabaseConnection, timezone: &str) -> NaiveDate {
    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT (NOW() AT TIME ZONE $1)::date AS today",
        vec![timezone.into()],
    );
    match db.query_one_raw(stmt).await {
        Ok(Some(row)) => match row.try_get::<NaiveDate>("", "today") {
            Ok(date) => date,
            Err(_) => Utc::now().date_naive(),
        },
        Ok(None) => Utc::now().date_naive(),
        Err(err) => {
            tracing::warn!(timezone, error = %err, "failed to resolve store local date, falling back to UTC");
            Utc::now().date_naive()
        }
    }
}

fn admin_url(ctx: &AppContext) -> String {
    let base = std::env::var("PUBLIC_URL")
        .ok()
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| u.starts_with("http"))
        .unwrap_or_else(|| seo::public_url(ctx));
    format!("{base}/admin/")
}

fn format_digest_alerts(language: Language, alerts: &[&Alert]) -> String {
    alerts
        .iter()
        .map(|a| {
            let label = match a.kind {
                "out_of_stock" => language.pick(
                    "item(ns) esgotado(s)",
                    "artículo(s) agotado(s)",
                    "item(s) out of stock",
                ),
                "refunds_open" => language.pick(
                    "estorno(s) pendente(s) ou com falha",
                    "reembolso(s) pendiente(s) o fallido(s)",
                    "pending or failed refund(s)",
                ),
                "email_failing" => language.pick(
                    "e-mail(s) que falharam no envio",
                    "correo(s) que fallaron al enviarse",
                    "e-mail(s) failing to send",
                ),
                "license_keys_out" => language.pick(
                    "produto(s) sem chaves de licença na lista",
                    "producto(s) sin claves de licencia en la lista",
                    "product(s) out of license keys",
                ),
                other => other,
            };
            if a.examples.is_empty() {
                format!("- {} {label}", a.count)
            } else {
                format!("- {} {label}: {}", a.count, a.examples.join(", "))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Sends at most one daily e-mail summary to active admins when there are critical alerts.
/// Returns the number of queued e-mails.
pub async fn send_alert_digest(ctx: &AppContext) -> Result<u64> {
    if !mail::is_configured(ctx).await? {
        return Ok(0);
    }
    let Some(settings) = store_settings::Entity::find_by_id("default".to_string())
        .one(&ctx.db)
        .await?
    else {
        return Ok(0);
    };
    let today = store_today(&ctx.db, &settings.timezone).await;
    if !should_send_digest(
        settings.alert_digest_enabled,
        today,
        settings.alert_digest_sent_on,
        true,
    ) {
        return Ok(0);
    }

    let health = health(ctx).await?;
    let urgent: Vec<&Alert> = health
        .alerts
        .iter()
        .filter(|a| a.severity == "critical")
        .collect();
    if !should_send_digest(
        settings.alert_digest_enabled,
        today,
        settings.alert_digest_sent_on,
        !urgent.is_empty(),
    ) {
        return Ok(0);
    }

    let admins = users::Entity::find()
        .filter(users::Column::Role.eq("admin"))
        .filter(users::Column::IsActive.eq(true))
        .all(&ctx.db)
        .await?;
    if admins.is_empty() {
        return Ok(0);
    }

    let language = Language::from_locale(&settings.default_locale);
    let summary = format_digest_alerts(language, &urgent);
    let link = admin_url(ctx);

    let txn = ctx.db.begin().await?;
    let claimed = txn
        .execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE store_settings \
             SET alert_digest_sent_on = $1 \
             WHERE id = 'default' \
               AND alert_digest_enabled = true \
               AND (alert_digest_sent_on IS NULL OR alert_digest_sent_on <> $1)",
            vec![today.into()],
        ))
        .await?;
    if claimed.rows_affected() == 0 {
        txn.commit().await?;
        return Ok(0);
    }

    for admin in &admins {
        let email = email_texts::alert_digest(
            language,
            &settings.store_name,
            &admin.email,
            &summary,
            &link,
        );
        mail::enqueue(&txn, email).await?;
    }
    txn.commit().await?;
    Ok(admins.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_pace_and_sales_drop() {
        assert_eq!(days_left(10, 0), None);
        assert_eq!(days_left(10, 30), Some(10));
        assert_eq!(days_left(-2, 5), Some(0));
        let week = |orders, cents| Totals {
            paid_orders: orders,
            net_revenue_cents: cents,
            ..Totals::default()
        };
        assert!(dropped(&week(1, 400), &week(6, 1000)));
        assert!(!dropped(&week(4, 600), &week(6, 1000)));
        // Too few sales before to say anything.
        assert!(!dropped(&week(0, 0), &week(2, 1000)));
    }

    #[test]
    fn a_dismissed_alert_returns_only_with_something_new() {
        let items = |keys: &[&str]| {
            keys.iter()
                .map(|k| (k.to_string(), k.to_string()))
                .collect()
        };
        let seen = HashSet::from(["a".to_string(), "b".to_string()]);
        assert!(dismissed(
            &alert("x", "warning", items(&["a"])).unwrap(),
            &seen
        ));
        assert!(!dismissed(
            &alert("x", "warning", items(&["a", "c"])).unwrap(),
            &seen
        ));
    }

    #[test]
    fn rankings_are_ordered_by_revenue() {
        let list = ranked(HashMap::from([
            ("b".to_string(), (9, 100)),
            ("a".to_string(), (1, 500)),
        ]));
        assert_eq!(list[0].name, "a");
        assert_eq!(list[1].quantity, 9);
    }

    #[test]
    fn product_margin_sums_variants_skips_missing_cost_and_orders_desc() {
        let p1 = Uuid::new_v4();
        let p2 = Uuid::new_v4();
        let p3 = Uuid::new_v4();
        let (rows, without_cost) = compute_products_margin([
            MarginInput {
                product_id: p1,
                title: "Shirt".to_string(),
                quantity: 2,
                unit_price_cents: 1000,
                unit_cost_cents: Some(600),
            },
            MarginInput {
                product_id: p1,
                title: "Shirt".to_string(),
                quantity: 1,
                unit_price_cents: 1000,
                unit_cost_cents: Some(500),
            },
            MarginInput {
                product_id: p2,
                title: "Jacket".to_string(),
                quantity: 1,
                unit_price_cents: 5000,
                unit_cost_cents: Some(2000),
            },
            MarginInput {
                product_id: p2,
                title: "Jacket".to_string(),
                quantity: 3,
                unit_price_cents: 5000,
                unit_cost_cents: None,
            },
            MarginInput {
                product_id: p3,
                title: "Freebie".to_string(),
                quantity: 1,
                unit_price_cents: 0,
                unit_cost_cents: Some(100),
            },
        ]);

        assert_eq!(without_cost, 3);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].product_id, p2);
        assert_eq!(rows[0].units, 1);
        assert_eq!(rows[0].revenue_cents, 5000);
        assert_eq!(rows[0].cost_cents, 2000);
        assert_eq!(rows[0].margin_cents, 3000);
        assert_eq!(rows[0].margin_pct, Some(60.0));

        assert_eq!(rows[1].product_id, p1);
        assert_eq!(rows[1].units, 3);
        assert_eq!(rows[1].revenue_cents, 3000);
        assert_eq!(rows[1].cost_cents, 1700);
        assert_eq!(rows[1].margin_cents, 1300);
        assert_eq!(rows[1].margin_pct, Some(43.3));

        assert_eq!(rows[2].product_id, p3);
        assert_eq!(rows[2].margin_cents, -100);
        assert_eq!(rows[2].margin_pct, None);
    }

    #[test]
    fn product_margin_caps_at_twenty() {
        let items = (0..25).map(|i| MarginInput {
            product_id: Uuid::new_v4(),
            title: format!("Item {i:02}"),
            quantity: 1,
            unit_price_cents: 1000 + i * 100,
            unit_cost_cents: Some(500),
        });
        let (rows, without_cost) = compute_products_margin(items);
        assert_eq!(without_cost, 0);
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0].title, "Item 24");
    }

    #[test]
    fn digest_decision_respects_enabled_date_and_urgency() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let yesterday = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();

        assert!(should_send_digest(true, today, None, true));
        assert!(should_send_digest(true, today, Some(yesterday), true));
        assert!(!should_send_digest(true, today, Some(today), true));
        assert!(!should_send_digest(true, today, None, false));
        assert!(!should_send_digest(false, today, None, true));
    }
}
