use std::collections::HashMap;

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    sea_query::{Expr, Func},
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, ExprTrait, PaginatorTrait, QueryFilter,
    QueryOrder, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::{
        manufacturers::{self, StorefrontManufacturer},
        products,
    },
    services::{
        audit::{self, AuditActor},
        catalog::{normalize_external_id, slugify},
    },
};

#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ListManufacturersFilter {
    pub search: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateManufacturerInput {
    pub name: String,
    pub slug: Option<String>,
    pub logo_url: Option<String>,
    pub website: Option<String>,
    pub external_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateManufacturerInput {
    pub name: Option<String>,
    pub slug: Option<String>,
    pub logo_url: Option<String>,
    pub website: Option<String>,
    pub external_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManufacturerDto {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub logo_url: Option<String>,
    pub website: Option<String>,
    pub external_id: Option<String>,
    pub products_count: u64,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
    pub updated_at: chrono::DateTime<chrono::FixedOffset>,
}

fn normalize_optional_url(field: &str, raw: Option<&str>) -> Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if val.chars().count() > 500 {
        return Err(Error::BadRequest(format!(
            "{field} must have at most 500 characters"
        )));
    }
    let lower = val.to_ascii_lowercase();
    if field == "website" && !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(Error::BadRequest(
            "website must start with http:// or https://".to_string(),
        ));
    }
    if field == "logo_url"
        && !lower.starts_with("http://")
        && !lower.starts_with("https://")
        && !val.starts_with('/')
    {
        return Err(Error::BadRequest(
            "logo_url must be a relative path (/...) or start with http:// or https://".to_string(),
        ));
    }
    Ok(Some(val.to_string()))
}

fn escape_like(term: &str) -> String {
    term.to_lowercase()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

async fn find_by_name_ci(
    db: &impl ConnectionTrait,
    name: &str,
    exclude_id: Option<Uuid>,
) -> Result<Option<manufacturers::Model>> {
    let normalized = name.trim().to_lowercase();
    let mut query = manufacturers::Entity::find().filter(
        Expr::expr(Func::lower(Expr::col(manufacturers::Column::Name))).eq(normalized),
    );
    if let Some(id) = exclude_id {
        query = query.filter(manufacturers::Column::Id.ne(id));
    }
    Ok(query.one(db).await?)
}

async fn ensure_unique_slug(db: &impl ConnectionTrait, base_slug: &str) -> Result<String> {
    let base = if base_slug.is_empty() {
        "manufacturer".to_string()
    } else {
        base_slug.to_string()
    };
    let mut candidate = base.clone();
    let mut suffix = 2u32;
    while manufacturers::Entity::find()
        .filter(manufacturers::Column::Slug.eq(&candidate))
        .one(db)
        .await?
        .is_some()
    {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    Ok(candidate)
}

/// Busca fabricante por nome (case-insensitive, trim) ou cria um novo se não existir.
pub async fn find_or_create_by_name(
    db: &impl ConnectionTrait,
    raw_name: &str,
) -> Result<manufacturers::Model> {
    let name = raw_name.trim();
    if name.is_empty() {
        return Err(Error::BadRequest("manufacturer name cannot be empty".to_string()));
    }
    if name.chars().count() > 150 {
        return Err(Error::BadRequest(
            "manufacturer name must have at most 150 characters".to_string(),
        ));
    }

    if let Some(existing) = find_by_name_ci(db, name, None).await? {
        return Ok(existing);
    }

    let slug = ensure_unique_slug(db, &slugify(name)).await?;
    let now = Utc::now().fixed_offset();
    let created = manufacturers::ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name.to_string()),
        slug: Set(slug),
        logo_url: Set(None),
        website: Set(None),
        external_id: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(db)
    .await?;

    Ok(created)
}

async fn hydrate_counts(
    db: &DatabaseConnection,
    rows: Vec<manufacturers::Model>,
) -> Result<Vec<ManufacturerDto>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }

    let ids: Vec<Uuid> = rows.iter().map(|m| m.id).collect();
    let linked = products::Entity::find()
        .filter(products::Column::ManufacturerId.is_in(ids))
        .all(db)
        .await?;

    let mut counts: HashMap<Uuid, u64> = HashMap::new();
    for p in linked {
        if let Some(mid) = p.manufacturer_id {
            *counts.entry(mid).or_insert(0) += 1;
        }
    }

    Ok(rows
        .into_iter()
        .map(|m| ManufacturerDto {
            products_count: counts.get(&m.id).copied().unwrap_or(0),
            id: m.id,
            name: m.name,
            slug: m.slug,
            logo_url: m.logo_url,
            website: m.website,
            external_id: m.external_id,
            created_at: m.created_at,
            updated_at: m.updated_at,
        })
        .collect())
}

pub async fn list_manufacturers(
    ctx: &AppContext,
    filter: ListManufacturersFilter,
) -> Result<Vec<ManufacturerDto>> {
    let mut query = manufacturers::Entity::find().order_by_asc(manufacturers::Column::Name);

    if let Some(term) = filter.search.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let pattern = format!("%{}%", escape_like(term));
        query = query.filter(
            Condition::any()
                .add(Expr::expr(Func::lower(Expr::col(manufacturers::Column::Name))).like(pattern.clone()))
                .add(Expr::expr(Func::lower(Expr::col(manufacturers::Column::Slug))).like(pattern.clone()))
                .add(
                    Expr::expr(Func::lower(Expr::col(manufacturers::Column::ExternalId)))
                        .like(pattern),
                ),
        );
    }

    let rows = query.all(&ctx.db).await?;
    hydrate_counts(&ctx.db, rows).await
}

pub async fn list_storefront_manufacturers(
    ctx: &AppContext,
) -> Result<Vec<StorefrontManufacturer>> {
    let rows = manufacturers::Entity::find()
        .order_by_asc(manufacturers::Column::Name)
        .all(&ctx.db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn get_manufacturer_by_id(ctx: &AppContext, id: Uuid) -> Result<ManufacturerDto> {
    let row = manufacturers::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    let mut items = hydrate_counts(&ctx.db, vec![row]).await?;
    items.pop().ok_or_else(|| Error::NotFound)
}

fn manufacturer_audit_snapshot(m: &manufacturers::Model) -> Value {
    json!({
        "name": m.name,
        "slug": m.slug,
        "logo_url": m.logo_url,
        "website": m.website,
        "external_id": m.external_id,
    })
}

pub async fn create_manufacturer(
    ctx: &AppContext,
    input: CreateManufacturerInput,
    actor: &AuditActor,
) -> Result<ManufacturerDto> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(Error::BadRequest("name is required".to_string()));
    }
    if name.chars().count() > 150 {
        return Err(Error::BadRequest(
            "name must have at most 150 characters".to_string(),
        ));
    }

    if find_by_name_ci(&ctx.db, &name, None).await?.is_some() {
        return Err(Error::BadRequest(format!(
            "manufacturer '{name}' already exists"
        )));
    }

    let slug = match input.slug {
        Some(raw) if !raw.trim().is_empty() => slugify(&raw),
        _ => slugify(&name),
    };
    if slug.is_empty() {
        return Err(Error::BadRequest("invalid slug".to_string()));
    }
    if manufacturers::Entity::find()
        .filter(manufacturers::Column::Slug.eq(&slug))
        .one(&ctx.db)
        .await?
        .is_some()
    {
        return Err(Error::BadRequest(format!(
            "manufacturer slug '{slug}' already exists"
        )));
    }

    let logo_url = normalize_optional_url("logo_url", input.logo_url.as_deref())?;
    let website = normalize_optional_url("website", input.website.as_deref())?;
    let external_id = normalize_external_id(input.external_id.as_deref())?;

    if let Some(ext) = &external_id {
        if manufacturers::Entity::find()
            .filter(manufacturers::Column::ExternalId.eq(ext))
            .one(&ctx.db)
            .await?
            .is_some()
        {
            return Err(Error::BadRequest(format!(
                "manufacturer external_id '{ext}' already exists"
            )));
        }
    }

    let now = Utc::now().fixed_offset();
    let created = manufacturers::ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name),
        slug: Set(slug),
        logo_url: Set(logo_url),
        website: Set(website),
        external_id: Set(external_id),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;

    let changes = audit::diff_objects(&json!({}), &manufacturer_audit_snapshot(&created));
    audit::record(
        &ctx.db,
        actor,
        "manufacturer.create",
        "manufacturer",
        created.id.to_string(),
        changes,
    )
    .await?;

    get_manufacturer_by_id(ctx, created.id).await
}

pub async fn update_manufacturer(
    ctx: &AppContext,
    id: Uuid,
    input: UpdateManufacturerInput,
    actor: &AuditActor,
) -> Result<ManufacturerDto> {
    let existing = manufacturers::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before_snap = manufacturer_audit_snapshot(&existing);
    let mut active: manufacturers::ActiveModel = existing.into();
    let mut updated_name: Option<String> = None;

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
        if find_by_name_ci(&ctx.db, &name, Some(id)).await?.is_some() {
            return Err(Error::BadRequest(format!(
                "manufacturer '{name}' already exists"
            )));
        }
        updated_name = Some(name.clone());
        active.name = Set(name);
    }

    if let Some(raw_slug) = input.slug {
        let slug = slugify(&raw_slug);
        if slug.is_empty() {
            return Err(Error::BadRequest("slug cannot be empty".to_string()));
        }
        if manufacturers::Entity::find()
            .filter(manufacturers::Column::Slug.eq(&slug))
            .filter(manufacturers::Column::Id.ne(id))
            .one(&ctx.db)
            .await?
            .is_some()
        {
            return Err(Error::BadRequest(format!(
                "manufacturer slug '{slug}' already exists"
            )));
        }
        active.slug = Set(slug);
    }

    if let Some(raw_logo) = input.logo_url {
        active.logo_url = Set(normalize_optional_url("logo_url", Some(&raw_logo))?);
    }

    if let Some(raw_website) = input.website {
        active.website = Set(normalize_optional_url("website", Some(&raw_website))?);
    }

    if let Some(raw_ext) = input.external_id {
        let ext = normalize_external_id(Some(&raw_ext))?;
        if let Some(ref ext_val) = ext {
            if manufacturers::Entity::find()
                .filter(manufacturers::Column::ExternalId.eq(ext_val))
                .filter(manufacturers::Column::Id.ne(id))
                .one(&ctx.db)
                .await?
                .is_some()
            {
                return Err(Error::BadRequest(format!(
                    "manufacturer external_id '{ext_val}' already exists"
                )));
            }
        }
        active.external_id = Set(ext);
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    // Mantém a coluna legada products.brand sincronizada com o novo nome do fabricante
    if let Some(name) = updated_name {
        products::Entity::update_many()
            .col_expr(products::Column::Brand, Expr::value(name))
            .filter(products::Column::ManufacturerId.eq(id))
            .exec(&ctx.db)
            .await?;
    }

    let diff = audit::diff_objects(&before_snap, &manufacturer_audit_snapshot(&updated));
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        audit::record(
            &ctx.db,
            actor,
            "manufacturer.update",
            "manufacturer",
            id.to_string(),
            diff,
        )
        .await?;
    }

    get_manufacturer_by_id(ctx, id).await
}

pub async fn delete_manufacturer(
    ctx: &AppContext,
    id: Uuid,
    actor: &AuditActor,
) -> Result<()> {
    let existing = manufacturers::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let in_use = products::Entity::find()
        .filter(products::Column::ManufacturerId.eq(id))
        .count(&ctx.db)
        .await?;
    if in_use > 0 {
        return Err(Error::BadRequest(format!(
            "manufacturer is in use by {in_use} product(s) and cannot be deleted"
        )));
    }

    let res = manufacturers::Entity::delete_by_id(id)
        .exec(&ctx.db)
        .await?;
    if res.rows_affected == 0 {
        return Err(Error::NotFound);
    }

    audit::record(
        &ctx.db,
        actor,
        "manufacturer.delete",
        "manufacturer",
        id.to_string(),
        json!({
            "name": { "before": existing.name, "after": Value::Null },
            "slug": { "before": existing.slug, "after": Value::Null },
        }),
    )
    .await?;

    Ok(())
}
