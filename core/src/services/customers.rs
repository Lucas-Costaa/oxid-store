use std::collections::HashMap;

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    sea_query::{Expr, Func},
    ColumnTrait, Condition, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::services::marketing;
use crate::{
    models::{orders, users},
    services::{
        account,
        audit::{self, AuditActor},
        catalog,
        checkout::{self, ListOrdersFilter, OrderDetail},
    },
};

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ListCustomersFilter {
    pub search: Option<String>,
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    /// name, email, created_at (default), orders_count, total_spent_cents.
    pub sort: Option<String>,
    /// `asc` or `desc` (default `desc`).
    pub order: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct ToggleCustomerInput {
    pub is_active: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateCustomerInput {
    pub name: Option<String>,
    pub document: Option<String>,
    pub phone: Option<String>,
    pub external_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CustomerSummary {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub document: Option<String>,
    pub phone: Option<String>,
    pub external_id: Option<String>,
    pub is_active: bool,
    pub orders_count: u64,
    pub total_spent_cents: i64,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PaginatedCustomers {
    pub items: Vec<CustomerSummary>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CustomerDetail {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub document: Option<String>,
    pub phone: Option<String>,
    pub external_id: Option<String>,
    pub is_active: bool,
    pub orders_count: u64,
    pub total_spent_cents: i64,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    /// The customer's own choice. Read only: the store cannot opt anyone in.
    pub marketing_opt_in: marketing::MarketingOptIn,
    pub orders: Vec<OrderDetail>,
}

pub async fn list_customers(
    ctx: &AppContext,
    filter: ListCustomersFilter,
) -> Result<PaginatedCustomers> {
    let page = filter.page.unwrap_or(1).max(1);
    let per_page = filter.per_page.unwrap_or(25).clamp(1, 100);

    let direction = match filter.order.as_deref() {
        Some("asc") => Order::Asc,
        _ => Order::Desc,
    };
    let sort = filter.sort.as_deref().unwrap_or("created_at");
    // Colunas agregadas (pedidos / total gasto) são ordenadas em memória.
    let aggregate_sort = matches!(sort, "orders_count" | "total_spent_cents");

    let mut query = users::Entity::find().filter(users::Column::Role.eq("customer"));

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
            let mut cond = Condition::any()
                .add(Expr::expr(Func::lower(Expr::col(users::Column::Name))).like(pattern.clone()))
                .add(Expr::expr(Func::lower(Expr::col(users::Column::Email))).like(pattern.clone()))
                .add(Expr::expr(Func::lower(Expr::col(users::Column::Phone))).like(pattern.clone()))
                .add(
                    Expr::expr(Func::lower(Expr::col(users::Column::ExternalId)))
                        .like(pattern.clone()),
                )
                .add(
                    Expr::expr(Func::lower(Expr::col(users::Column::Document))).like(pattern),
                );
            if let Ok(Some(norm_doc)) = account::normalize_document(Some(term)) {
                let doc_pattern = format!("%{}%", norm_doc.to_lowercase());
                cond = cond.add(
                    Expr::expr(Func::lower(Expr::col(users::Column::Document))).like(doc_pattern),
                );
            }
            query = query.filter(cond);
        }
    }

    query = match sort {
        "name" => query.order_by(users::Column::Name, direction.clone()),
        "email" => query.order_by(users::Column::Email, direction.clone()),
        _ => query.order_by(users::Column::CreatedAt, direction.clone()),
    };

    let (rows, total) = if aggregate_sort {
        let all = query.all(&ctx.db).await?;
        let total = all.len() as u64;
        (all, total)
    } else {
        let paginator = query.paginate(&ctx.db, per_page);
        let total = paginator.num_items().await?;
        (paginator.fetch_page(page - 1).await?, total)
    };

    if rows.is_empty() {
        return Ok(PaginatedCustomers {
            items: vec![],
            page,
            per_page,
            total,
        });
    }

    let customer_ids: Vec<Uuid> = rows.iter().map(|u| u.id).collect();
    let customer_orders = orders::Entity::find()
        .filter(orders::Column::CustomerId.is_in(customer_ids))
        .all(&ctx.db)
        .await?;

    // Agrega contagem e total gasto (pedidos pagos/processados/enviados/entregues) em lote
    let mut stats_map: HashMap<Uuid, (u64, i64)> = HashMap::new();
    for o in customer_orders {
        if let Some(cid) = o.customer_id {
            let entry = stats_map.entry(cid).or_insert((0, 0));
            entry.0 += 1;
            if matches!(
                o.status.as_str(),
                "paid" | "processing" | "shipped" | "delivered"
            ) {
                entry.1 += o.total_cents;
            }
        }
    }

    let mut items: Vec<CustomerSummary> = rows
        .into_iter()
        .map(|u| {
            let (orders_count, total_spent_cents) = stats_map.get(&u.id).copied().unwrap_or((0, 0));
            CustomerSummary {
                id: u.id,
                name: u.name,
                email: u.email,
                document: u.document,
                phone: u.phone,
                external_id: u.external_id,
                is_active: u.is_active,
                orders_count,
                total_spent_cents,
                created_at: u.created_at,
            }
        })
        .collect();

    if aggregate_sort {
        let desc = matches!(direction, Order::Desc);
        items.sort_by(|a, b| {
            let ord = if sort == "orders_count" {
                a.orders_count.cmp(&b.orders_count)
            } else {
                a.total_spent_cents.cmp(&b.total_spent_cents)
            };
            if desc { ord.reverse() } else { ord }
        });
        let start = ((page - 1) * per_page) as usize;
        items = items.into_iter().skip(start).take(per_page as usize).collect();
    }

    Ok(PaginatedCustomers {
        items,
        page,
        per_page,
        total,
    })
}

pub async fn get_customer_detail(ctx: &AppContext, id: Uuid) -> Result<CustomerDetail> {
    let user = users::Entity::find_by_id(id)
        .filter(users::Column::Role.eq("customer"))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let paginated_orders = checkout::list_orders(
        ctx,
        Some(user.id),
        ListOrdersFilter {
            status: None,
            page: Some(1),
            per_page: Some(50),
            ..Default::default()
        },
    )
    .await?;

    let orders_count = paginated_orders.total;
    let total_spent_cents = paginated_orders
        .items
        .iter()
        .filter(|o| {
            matches!(
                o.status.as_str(),
                "paid" | "processing" | "shipped" | "delivered"
            )
        })
        .map(|o| o.total_cents)
        .sum();

    Ok(CustomerDetail {
        id: user.id,
        name: user.name,
        email: user.email,
        document: user.document,
        phone: user.phone,
        external_id: user.external_id,
        is_active: user.is_active,
        orders_count,
        total_spent_cents,
        created_at: user.created_at,
        marketing_opt_in: marketing::status(&ctx.db, user.id).await?,
        orders: paginated_orders.items,
    })
}

pub async fn update_customer(
    ctx: &AppContext,
    id: Uuid,
    input: UpdateCustomerInput,
    actor: &AuditActor,
) -> Result<CustomerDetail> {
    let user = users::Entity::find_by_id(id)
        .filter(users::Column::Role.eq("customer"))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before = json!({
        "name": user.name,
        "document": user.document,
        "phone": user.phone,
        "external_id": user.external_id,
    });
    let mut active: users::ActiveModel = user.into();

    if let Some(raw_name) = input.name {
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            return Err(Error::BadRequest("name cannot be empty".to_string()));
        }
        if name.chars().count() > 150 {
            return Err(Error::BadRequest(
                "name must have at most 150 characters".to_string(),
            ));
        }
        active.name = Set(name);
    }

    if let Some(raw_doc) = input.document {
        active.document = Set(account::normalize_document(Some(&raw_doc))?);
    }

    if let Some(raw_phone) = input.phone {
        active.phone = Set(account::normalize_phone(Some(&raw_phone))?);
    }

    if let Some(raw_ext) = input.external_id {
        let ext = catalog::normalize_external_id(Some(&raw_ext))?;
        if let Some(ref ext_val) = ext {
            if users::Entity::find()
                .filter(users::Column::ExternalId.eq(ext_val))
                .filter(users::Column::Id.ne(id))
                .one(&ctx.db)
                .await?
                .is_some()
            {
                return Err(Error::BadRequest(format!(
                    "customer external_id '{ext_val}' already exists"
                )));
            }
        }
        active.external_id = Set(ext);
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    let after = json!({
        "name": updated.name,
        "document": updated.document,
        "phone": updated.phone,
        "external_id": updated.external_id,
    });
    let diff = audit::diff_objects(&before, &after);
    if !diff.as_object().is_none_or(|m| m.is_empty()) {
        audit::record(
            &ctx.db,
            actor,
            "customer.update",
            "customer",
            id.to_string(),
            diff,
        )
        .await?;
    }

    get_customer_detail(ctx, id).await
}

pub async fn toggle_customer(
    ctx: &AppContext,
    id: Uuid,
    is_active: bool,
    actor: &AuditActor,
) -> Result<CustomerSummary> {
    let user = users::Entity::find_by_id(id)
        .filter(users::Column::Role.eq("customer"))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let was_active = user.is_active;
    let email = user.email.clone();
    let mut active: users::ActiveModel = user.into();
    active.is_active = Set(is_active);
    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    if was_active != updated.is_active {
        audit::record(
            &ctx.db,
            actor,
            "customer.toggle",
            "customer",
            updated.id.to_string(),
            json!({
                "email": email,
                "is_active": { "before": was_active, "after": updated.is_active },
            }),
        )
        .await?;
    }

    let detail = get_customer_detail(ctx, updated.id).await?;
    Ok(CustomerSummary {
        id: detail.id,
        name: detail.name,
        email: detail.email,
        document: detail.document,
        phone: detail.phone,
        external_id: detail.external_id,
        is_active: detail.is_active,
        orders_count: detail.orders_count,
        total_spent_cents: detail.total_spent_cents,
        created_at: detail.created_at,
    })
}
