use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{sea_query::Expr, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    models::collections,
    services::{
        audit::{self, AuditActor},
        catalog,
    },
};

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateCollectionInput {
    pub name: String,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub position: Option<i32>,
    /// Category this one sits under. Up to three levels.
    pub parent_id: Option<Uuid>,
    pub image_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
pub struct UpdateCollectionInput {
    pub name: Option<String>,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub position: Option<i32>,
    /// `null` moves it to the top level; absent leaves it where it is.
    #[serde(default, deserialize_with = "catalog::deserialize_double_option")]
    pub parent_id: Option<Option<Uuid>>,
    /// An empty text removes the image.
    pub image_url: Option<String>,
}

/// Levels a category tree may have: more than this does not fit a store menu.
const MAX_DEPTH: usize = 3;

/// `id` and every category under it.
pub fn subtree(all: &[collections::Model], id: Uuid) -> Vec<Uuid> {
    let mut found = vec![id];
    let mut next = 0;
    while next < found.len() {
        let parent = Some(found[next]);
        for child in all.iter().filter(|c| c.parent_id == parent) {
            if !found.contains(&child.id) {
                found.push(child.id);
            }
        }
        next += 1;
    }
    found
}

/// The categories above `id`, the nearest first.
pub fn ancestors(all: &[collections::Model], id: Uuid) -> Vec<Uuid> {
    let parent_of = |id: Uuid| all.iter().find(|c| c.id == id).and_then(|c| c.parent_id);
    let mut found = Vec::new();
    let mut current = id;
    while let Some(parent) = parent_of(current) {
        if parent == id || found.contains(&parent) {
            break;
        }
        found.push(parent);
        current = parent;
    }
    found
}

/// Refuses a parent that does not exist, sits under `id`, or would make the tree too deep.
fn check_parent(all: &[collections::Model], id: Option<Uuid>, parent: Uuid) -> Result<()> {
    let bad = |message: &str| Err(Error::BadRequest(message.to_string()));
    if !all.iter().any(|c| c.id == parent) {
        return bad("parent collection not found");
    }
    let below = id.map(|id| subtree(all, id)).unwrap_or_default();
    if below.contains(&parent) {
        return bad("a collection cannot be under itself");
    }
    let height = id.map_or(1, |id| {
        let level = |c: &Uuid| ancestors(all, *c).len() - ancestors(all, id).len();
        1 + below.iter().map(level).max().unwrap_or(0)
    });
    if ancestors(all, parent).len() + 1 + height > MAX_DEPTH {
        return bad("collections can have at most 3 levels");
    }
    Ok(())
}

fn image(raw: Option<String>) -> Option<String> {
    raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

pub async fn list_collections(ctx: &AppContext) -> Result<Vec<collections::Model>> {
    let items = collections::Entity::find()
        .order_by_asc(collections::Column::Position)
        .order_by_asc(collections::Column::Name)
        .all(&ctx.db)
        .await?;
    Ok(items)
}

fn collection_snapshot(c: &collections::Model) -> Value {
    json!({
        "name": c.name,
        "slug": c.slug,
        "description": c.description,
        "position": c.position,
        "parent_id": c.parent_id,
        "image_url": c.image_url,
    })
}

pub async fn create_collection(
    ctx: &AppContext,
    input: CreateCollectionInput,
    actor: &AuditActor,
) -> Result<collections::Model> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(Error::BadRequest("name is required".to_string()));
    }

    let slug = match input.slug {
        Some(raw) if !raw.trim().is_empty() => catalog::slugify(&raw),
        _ => catalog::slugify(&name),
    };
    if slug.is_empty() {
        return Err(Error::BadRequest("invalid slug".to_string()));
    }

    if collections::Entity::find()
        .filter(collections::Column::Slug.eq(&slug))
        .one(&ctx.db)
        .await?
        .is_some()
    {
        return Err(Error::BadRequest(format!("collection slug '{slug}' already exists")));
    }

    if let Some(parent) = input.parent_id {
        check_parent(&list_collections(ctx).await?, None, parent)?;
    }

    let now = Utc::now().fixed_offset();
    let created = collections::ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name),
        slug: Set(slug),
        description: Set(input.description),
        position: Set(input.position.unwrap_or(0)),
        parent_id: Set(input.parent_id),
        image_url: Set(image(input.image_url)),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&ctx.db)
    .await?;

    let changes = audit::diff_objects(&json!({}), &collection_snapshot(&created));
    audit::record(
        &ctx.db,
        actor,
        "collection.create",
        "collection",
        created.id.to_string(),
        changes,
    )
    .await?;

    Ok(created)
}

pub async fn update_collection(
    ctx: &AppContext,
    id: Uuid,
    input: UpdateCollectionInput,
    actor: &AuditActor,
) -> Result<collections::Model> {
    let existing = collections::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let before_snap = collection_snapshot(&existing);
    let mut active: collections::ActiveModel = existing.into();

    if let Some(name) = input.name {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Err(Error::BadRequest("name cannot be empty".to_string()));
        }
        active.name = Set(trimmed);
    }

    if let Some(raw_slug) = input.slug {
        let slug = catalog::slugify(&raw_slug);
        if slug.is_empty() {
            return Err(Error::BadRequest("slug cannot be empty".to_string()));
        }
        if collections::Entity::find()
            .filter(collections::Column::Slug.eq(&slug))
            .filter(collections::Column::Id.ne(id))
            .one(&ctx.db)
            .await?
            .is_some()
        {
            return Err(Error::BadRequest(format!("collection slug '{slug}' already exists")));
        }
        active.slug = Set(slug);
    }

    if let Some(desc) = input.description {
        active.description = Set(Some(desc));
    }
    if let Some(pos) = input.position {
        active.position = Set(pos);
    }
    if let Some(parent) = input.parent_id {
        if let Some(parent) = parent {
            check_parent(&list_collections(ctx).await?, Some(id), parent)?;
        }
        active.parent_id = Set(parent);
    }
    if let Some(url) = input.image_url {
        active.image_url = Set(image(Some(url)));
    }

    active.updated_at = Set(Utc::now().fixed_offset());
    let updated = active.update(&ctx.db).await?;

    let diff = audit::diff_objects(&before_snap, &collection_snapshot(&updated));
    if diff.as_object().is_some_and(|m| !m.is_empty()) {
        audit::record(
            &ctx.db,
            actor,
            "collection.update",
            "collection",
            id.to_string(),
            diff,
        )
        .await?;
    }

    Ok(updated)
}

pub async fn delete_collection(ctx: &AppContext, id: Uuid, actor: &AuditActor) -> Result<()> {
    let existing = collections::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    let before_snap = collection_snapshot(&existing);

    // Its subcategories move up one level instead of being left loose.
    collections::Entity::update_many()
        .col_expr(collections::Column::ParentId, Expr::value(existing.parent_id))
        .filter(collections::Column::ParentId.eq(id))
        .exec(&ctx.db)
        .await?;

    let res = collections::Entity::delete_by_id(id).exec(&ctx.db).await?;
    if res.rows_affected == 0 {
        return Err(Error::NotFound);
    }

    let changes = audit::diff_objects(&before_snap, &json!({}));
    audit::record(
        &ctx.db,
        actor,
        "collection.delete",
        "collection",
        id.to_string(),
        changes,
    )
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u128, parent: Option<u128>) -> collections::Model {
        let now = Utc::now().fixed_offset();
        collections::Model {
            id: Uuid::from_u128(id),
            name: id.to_string(),
            slug: id.to_string(),
            description: None,
            position: 0,
            parent_id: parent.map(Uuid::from_u128),
            image_url: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn ids(list: &[u128]) -> Vec<Uuid> {
        list.iter().copied().map(Uuid::from_u128).collect()
    }

    #[test]
    fn walks_the_tree_both_ways() {
        let all = [node(1, None), node(2, Some(1)), node(3, Some(2)), node(4, None)];
        assert_eq!(subtree(&all, Uuid::from_u128(1)), ids(&[1, 2, 3]));
        assert_eq!(ancestors(&all, Uuid::from_u128(3)), ids(&[2, 1]));
    }

    #[test]
    fn refuses_loops_and_a_fourth_level() {
        let all = [node(1, None), node(2, Some(1)), node(3, Some(2)), node(4, None), node(5, Some(4))];
        let under = |id: u128, parent: u128| check_parent(&all, Some(Uuid::from_u128(id)), Uuid::from_u128(parent));
        assert!(under(1, 1).is_err());
        assert!(under(1, 3).is_err());
        assert!(under(4, 3).is_err());
        assert!(under(4, 2).is_err());
        assert!(under(4, 1).is_ok());
        assert!(check_parent(&all, None, Uuid::from_u128(2)).is_ok());
        assert!(check_parent(&all, None, Uuid::from_u128(3)).is_err());
    }
}
