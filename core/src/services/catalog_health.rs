//! O que falta ou parece errado no catálogo, em uma resposta que a IA consegue agir em cima.

use std::collections::HashSet;

use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde_json::{json, Value};

use crate::models::{product_images, product_variants, products};

const EXAMPLES: usize = 30;

#[derive(Default)]
struct Issue {
    count: usize,
    examples: Vec<Value>,
}

impl Issue {
    fn add(&mut self, example: Value) {
        self.count += 1;
        if self.examples.len() < EXAMPLES {
            self.examples.push(example);
        }
    }
}

/// Olha rascunhos e produtos ativos; arquivados ficam de fora.
pub async fn report(ctx: &AppContext) -> Result<Value> {
    let all = products::Entity::find()
        .filter(products::Column::Status.ne("archived"))
        .order_by_asc(products::Column::Title)
        .all(&ctx.db)
        .await?;
    let ids: Vec<_> = all.iter().map(|p| p.id).collect();
    let variants = product_variants::Entity::find()
        .filter(product_variants::Column::ProductId.is_in(ids.clone()))
        .all(&ctx.db)
        .await?;
    let with_image: HashSet<_> = product_images::Entity::find()
        .filter(product_images::Column::ProductId.is_in(ids))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|i| i.product_id)
        .collect();

    let names = [
        "missing_image",
        "missing_description",
        "missing_ncm",
        "no_variant",
        "missing_gtin",
        "missing_weight",
        "price_zero",
        "price_below_cost",
        "compare_at_not_above_price",
        "active_without_stock",
        "waiting_in_draft",
    ];
    let mut issues: Vec<Issue> = names.iter().map(|_| Issue::default()).collect();
    let mut flag = |name: &str, example: Value| {
        if let Some(i) = names.iter().position(|n| *n == name) {
            issues[i].add(example);
        }
    };

    for p in &all {
        let about = json!({ "product_id": p.id, "title": p.title, "status": p.status });
        let own: Vec<_> = variants.iter().filter(|v| v.product_id == p.id).collect();
        let has_image = with_image.contains(&p.id) || own.iter().any(|v| v.image_url.is_some());
        if !has_image {
            flag("missing_image", about.clone());
        }
        if p.description.as_deref().is_none_or(|d| d.trim().is_empty()) {
            flag("missing_description", about.clone());
        }
        if p.status == "draft" {
            flag("waiting_in_draft", about.clone());
        }
        if p.product_type == super::catalog::AFFILIATE_PRODUCT_TYPE {
            continue;
        }
        if p.ncm.is_none() {
            flag("missing_ncm", about.clone());
        }
        if own.is_empty() {
            flag("no_variant", about.clone());
        } else if p.status == "active"
            && p.product_type != "digital"
            && own.iter().all(|v| v.available_stock() == 0)
        {
            flag("active_without_stock", about.clone());
        }
        for v in own {
            let line = json!({ "product_id": p.id, "variant_id": v.id, "sku": v.sku, "title": p.title, "price_cents": v.price_cents });
            if v.gtin.is_none() {
                flag("missing_gtin", line.clone());
            }
            if v.weight_grams == 0 {
                flag("missing_weight", line.clone());
            }
            if v.price_cents == 0 {
                flag("price_zero", line.clone());
            } else if v.cost_cents.is_some_and(|c| v.price_cents < c) {
                flag("price_below_cost", line.clone());
            }
            if v.compare_at_price_cents.is_some_and(|c| c <= v.price_cents) {
                flag("compare_at_not_above_price", line);
            }
        }
    }

    let found: Vec<Value> = names
        .iter()
        .zip(issues)
        .filter(|(_, issue)| issue.count > 0)
        .map(|(name, issue)| json!({ "issue": name, "count": issue.count, "examples": issue.examples }))
        .collect();
    Ok(json!({
        "products_checked": all.len(),
        "variants_checked": variants.len(),
        "issues": found,
    }))
}
