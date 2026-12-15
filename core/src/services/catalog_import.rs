//! Importação de catálogo pensada para uma IA: quem lê a planilha é o cliente de IA, que envia as
//! linhas; o core calcula uma prévia, só aplica o que foi mostrado e sabe desfazer.
//!
//! Regras: o SKU identifica a variante; produtos novos entram como rascunho; campo ausente ou vazio
//! não altera nada; coleções só são acrescentadas.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    models::{
        catalog_import_changes, catalog_imports, collection_products, collections,
        product_variants, products,
    },
    services::{
        audit::{self, AuditActor},
        catalog, collections as collection_service,
    },
};

pub const ROWS_PER_CALL: usize = 200;
pub const ROWS_PER_IMPORT: usize = 5_000;
const PREVIEW_ROWS: usize = 40;
const PAGE_SIZE: usize = 100;

/// Uma linha da planilha, já mapeada pela IA para os nomes da loja.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub sku: String,
    pub title: Option<String>,
    pub variant_title: Option<String>,
    pub description: Option<String>,
    pub brand: Option<String>,
    pub collections: Option<Vec<String>>,
    pub ncm: Option<String>,
    pub origin_code: Option<String>,
    pub product_external_id: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub price_cents: Option<i64>,
    pub compare_at_price_cents: Option<i64>,
    pub cost_cents: Option<i64>,
    pub stock_quantity: Option<i32>,
    pub gtin: Option<String>,
    pub external_id: Option<String>,
    pub weight_grams: Option<i32>,
    pub length_cm: Option<i32>,
    pub width_cm: Option<i32>,
    pub height_cm: Option<i32>,
    pub image_url: Option<String>,
    pub attributes: Option<Value>,
}

/// O que a IA lê antes de mapear as colunas.
#[must_use]
pub fn schema() -> Value {
    let text = |d: &str| json!({ "type": "string", "description": d });
    let int = |d: &str| json!({ "type": "integer", "minimum": 0, "description": d });
    json!({
        "row": {
            "type": "object",
            "required": ["sku"],
            "additionalProperties": false,
            "properties": {
                "sku": text("Identifies the variant. Compared in upper case."),
                "title": text("Product name. Required for a new product. Rows with the same title become variants of one product."),
                "variant_title": text("Variant name, such as a size or colour. Defaults to the product title."),
                "description": text("Product description, plain text."),
                "brand": text("Manufacturer name. Created when unknown."),
                "collections": { "type": "array", "items": { "type": "string" }, "description": "Collection names. Created when unknown. Only added, never removed." },
                "ncm": text("Brazilian NCM, 8 digits."),
                "origin_code": text("Merchandise origin, 0 to 8."),
                "product_external_id": text("Id of the product in another system. Groups rows better than the title."),
                "seo_title": text("Search result title."),
                "seo_description": text("Search result description."),
                "price_cents": int("Price in integer cents: 19.90 is 1990. Required for a new variant."),
                "compare_at_price_cents": int("Previous price in cents, shown crossed out."),
                "cost_cents": int("Unit cost in cents. Never shown to customers."),
                "stock_quantity": int("Physical stock. Sets the value; it does not add."),
                "gtin": text("EAN/GTIN barcode."),
                "external_id": text("Id of the variant in another system."),
                "weight_grams": int("Weight in grams."),
                "length_cm": int("Length in cm."),
                "width_cm": int("Width in cm."),
                "height_cm": int("Height in cm."),
                "image_url": text("Address of the variant image (https or a /media path)."),
                "attributes": { "type": "object", "description": "Free attributes, such as {\"color\":\"blue\"}." }
            }
        },
        "limits": { "rows_per_call": ROWS_PER_CALL, "rows_per_import": ROWS_PER_IMPORT },
        "rules": [
            "New products are created as drafts. Activate them after the owner reviews them.",
            "A missing or empty field keeps the current value. Imports never delete products.",
            "Convert prices to integer cents and check the decimal separator of the file.",
            "Show the preview to the owner and apply only after they confirm."
        ]
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    CreateProduct,
    AddVariant,
    Update,
    Unchanged,
    Refused,
}

#[derive(Clone, Debug, Serialize)]
pub struct Planned {
    /// Posição da linha, a partir de 1.
    pub row: usize,
    pub sku: String,
    pub action: Action,
    pub product: String,
    /// `campo: [antes, depois]`.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub changes: Map<String, Value>,
    /// O que entra numa variante nova, para o lojista conferir.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub values: Map<String, Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip)]
    group: String,
    #[serde(skip)]
    product_id: Option<Uuid>,
    #[serde(skip)]
    variant_id: Option<Uuid>,
    #[serde(skip)]
    input: Row,
}

/// Estado atual da loja que a prévia compara.
#[derive(Default)]
pub struct Snapshot {
    pub products: HashMap<Uuid, products::Model>,
    pub variants: HashMap<String, product_variants::Model>,
    pub product_collections: HashMap<Uuid, Vec<String>>,
    pub variant_external_ids: HashMap<String, String>,
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn normalize(mut row: Row) -> Row {
    row.sku = row.sku.trim().to_uppercase();
    for field in [
        &mut row.title,
        &mut row.variant_title,
        &mut row.description,
        &mut row.brand,
        &mut row.ncm,
        &mut row.origin_code,
        &mut row.product_external_id,
        &mut row.seo_title,
        &mut row.seo_description,
        &mut row.gtin,
        &mut row.external_id,
        &mut row.image_url,
    ] {
        *field = clean(field.take());
    }
    row.collections = row
        .collections
        .map(|list| {
            list.into_iter()
                .filter_map(|c| clean(Some(c)))
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty());
    row
}

fn check(row: &mut Row) -> Vec<String> {
    let mut errors = Vec::new();
    if row.sku.is_empty() {
        errors.push("sku is required".to_string());
    }
    for (name, value, max) in [
        ("sku", Some(&row.sku), 100),
        ("title", row.title.as_ref(), 255),
        ("variant_title", row.variant_title.as_ref(), 255),
        ("brand", row.brand.as_ref(), 150),
        ("description", row.description.as_ref(), 20_000),
    ] {
        if value.is_some_and(|v| v.chars().count() > max) {
            errors.push(format!("{name} must have at most {max} characters"));
        }
    }
    for (name, value) in [
        ("price_cents", row.price_cents),
        ("compare_at_price_cents", row.compare_at_price_cents),
        ("cost_cents", row.cost_cents),
        ("stock_quantity", row.stock_quantity.map(i64::from)),
        ("weight_grams", row.weight_grams.map(i64::from)),
        ("length_cm", row.length_cm.map(i64::from)),
        ("width_cm", row.width_cm.map(i64::from)),
        ("height_cm", row.height_cm.map(i64::from)),
    ] {
        if value.is_some_and(|v| v < 0) {
            errors.push(format!("{name} must be zero or positive"));
        }
    }
    // Os mesmos formatos aceitos no cadastro manual, já normalizados.
    match catalog::validate_ncm(row.ncm.as_deref()) {
        Ok(v) => row.ncm = v,
        Err(e) => errors.push(e.to_string()),
    }
    match catalog::validate_origin_code(row.origin_code.as_deref()) {
        Ok(v) => row.origin_code = v,
        Err(e) => errors.push(e.to_string()),
    }
    match catalog::validate_gtin(row.gtin.as_deref()) {
        Ok(v) => row.gtin = v,
        Err(e) => errors.push(e.to_string()),
    }
    for field in [&mut row.external_id, &mut row.product_external_id] {
        match catalog::normalize_external_id(field.as_deref()) {
            Ok(v) => *field = v,
            Err(e) => errors.push(e.to_string()),
        }
    }
    if row.image_url.as_ref().is_some_and(|u| {
        !(u.starts_with("https://") || u.starts_with("http://") || u.starts_with("/media/"))
    }) {
        errors.push("image_url must be a web address or a /media path".to_string());
    }
    if row.attributes.as_ref().is_some_and(|a| !a.is_object()) {
        errors.push("attributes must be an object".to_string());
    }
    errors
}

fn diff<T: Serialize + PartialEq>(
    changes: &mut Map<String, Value>,
    field: &str,
    before: &T,
    after: Option<T>,
) {
    if let Some(after) = after {
        if &after != before {
            changes.insert(field.to_string(), json!([before, after]));
        }
    }
}

fn product_diff(
    snapshot: &Snapshot,
    product: &products::Model,
    row: &Row,
    changes: &mut Map<String, Value>,
) {
    diff(
        changes,
        "title",
        &Some(product.title.clone()),
        row.title.clone().map(Some),
    );
    diff(
        changes,
        "description",
        &product.description,
        row.description.clone().map(Some),
    );
    if row.brand.as_ref().is_some_and(|b| {
        product
            .brand
            .as_ref()
            .is_none_or(|p| p.to_lowercase() != b.to_lowercase())
    }) {
        changes.insert("brand".to_string(), json!([product.brand, row.brand]));
    }
    diff(changes, "ncm", &product.ncm, row.ncm.clone().map(Some));
    diff(
        changes,
        "origin_code",
        &product.origin_code,
        row.origin_code.clone().map(Some),
    );
    diff(
        changes,
        "product_external_id",
        &product.external_id,
        row.product_external_id.clone().map(Some),
    );
    diff(
        changes,
        "seo_title",
        &product.seo_title,
        row.seo_title.clone().map(Some),
    );
    diff(
        changes,
        "seo_description",
        &product.seo_description,
        row.seo_description.clone().map(Some),
    );
    if let Some(wanted) = &row.collections {
        let current = snapshot
            .product_collections
            .get(&product.id)
            .cloned()
            .unwrap_or_default();
        let added: Vec<&String> = wanted
            .iter()
            .filter(|w| !current.iter().any(|c| c.to_lowercase() == w.to_lowercase()))
            .collect();
        if !added.is_empty() {
            changes.insert("add_collections".to_string(), json!([current, added]));
        }
    }
}

fn variant_diff(variant: &product_variants::Model, row: &Row, changes: &mut Map<String, Value>) {
    diff(
        changes,
        "variant_title",
        &variant.title,
        row.variant_title.clone(),
    );
    diff(
        changes,
        "price_cents",
        &variant.price_cents,
        row.price_cents,
    );
    diff(
        changes,
        "compare_at_price_cents",
        &variant.compare_at_price_cents,
        row.compare_at_price_cents.map(|v| (v > 0).then_some(v)),
    );
    diff(
        changes,
        "cost_cents",
        &variant.cost_cents,
        row.cost_cents.map(Some),
    );
    diff(
        changes,
        "stock_quantity",
        &variant.stock_quantity,
        row.stock_quantity,
    );
    diff(changes, "gtin", &variant.gtin, row.gtin.clone().map(Some));
    diff(
        changes,
        "external_id",
        &variant.external_id,
        row.external_id.clone().map(Some),
    );
    diff(
        changes,
        "weight_grams",
        &variant.weight_grams,
        row.weight_grams,
    );
    diff(changes, "length_cm", &variant.length_cm, row.length_cm);
    diff(changes, "width_cm", &variant.width_cm, row.width_cm);
    diff(changes, "height_cm", &variant.height_cm, row.height_cm);
    diff(
        changes,
        "image_url",
        &variant.image_url,
        row.image_url.clone().map(Some),
    );
    diff(
        changes,
        "attributes",
        &variant.attributes,
        row.attributes.clone(),
    );
}

/// Coisas que um lojista gostaria de conferir antes de aplicar.
fn warnings(row: &Row, current: Option<&product_variants::Model>) -> Vec<String> {
    let mut out = Vec::new();
    let price = row.price_cents.or(current.map(|v| v.price_cents));
    if price == Some(0) {
        out.push("price is zero".to_string());
    }
    if let (Some(price), Some(cost)) =
        (price, row.cost_cents.or(current.and_then(|v| v.cost_cents)))
    {
        if price > 0 && price < cost {
            out.push("price is below cost".to_string());
        }
    }
    if let (Some(new), Some(old)) = (row.price_cents, current.map(|v| v.price_cents)) {
        if old > 0 && (new > old.saturating_mul(2) || new < old / 2) {
            out.push(format!("price changes a lot: {old} to {new} cents"));
        }
    }
    if let (Some(price), Some(before)) = (price, row.compare_at_price_cents) {
        if before > 0 && before <= price {
            out.push("compare_at_price_cents is not above the price".to_string());
        }
    }
    out
}

/// Completa os dados de produto com o que outras linhas dele trazem.
fn merge_product(into: &mut Row, from: &Row) {
    for (target, source) in [
        (&mut into.title, &from.title),
        (&mut into.description, &from.description),
        (&mut into.brand, &from.brand),
        (&mut into.ncm, &from.ncm),
        (&mut into.origin_code, &from.origin_code),
        (&mut into.product_external_id, &from.product_external_id),
        (&mut into.seo_title, &from.seo_title),
        (&mut into.seo_description, &from.seo_description),
    ] {
        if target.is_none() {
            target.clone_from(source);
        }
    }
    if let Some(extra) = &from.collections {
        let list = into.collections.get_or_insert_with(Vec::new);
        for name in extra {
            if !list.iter().any(|c| c.to_lowercase() == name.to_lowercase()) {
                list.push(name.clone());
            }
        }
    }
}

/// O que uma linha ainda acrescenta ao produto depois das anteriores.
fn not_yet_defined(row: &Row, first: Option<&Row>) -> Row {
    let mut own = row.clone();
    if let Some(first) = first {
        for (target, earlier) in [
            (&mut own.title, &first.title),
            (&mut own.description, &first.description),
            (&mut own.brand, &first.brand),
            (&mut own.ncm, &first.ncm),
            (&mut own.origin_code, &first.origin_code),
            (&mut own.product_external_id, &first.product_external_id),
            (&mut own.seo_title, &first.seo_title),
            (&mut own.seo_description, &first.seo_description),
        ] {
            if earlier.is_some() {
                *target = None;
            }
        }
        if let (Some(list), Some(earlier)) = (&mut own.collections, &first.collections) {
            list.retain(|name| {
                !earlier
                    .iter()
                    .any(|c| c.to_lowercase() == name.to_lowercase())
            });
        }
    }
    own
}

fn new_values(row: &Row) -> Map<String, Value> {
    let mut values = match serde_json::to_value(row) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    values.remove("sku");
    values.retain(|_, v| !v.is_null());
    values
}

fn group_key(row: &Row) -> Option<String> {
    row.product_external_id
        .as_ref()
        .map(|id| format!("ext:{id}"))
        .or_else(|| {
            row.title
                .as_ref()
                .map(|t| format!("slug:{}", catalog::slugify(t)))
        })
}

fn existing_product<'a>(snapshot: &'a Snapshot, row: &Row) -> Option<&'a products::Model> {
    if let Some(ext) = &row.product_external_id {
        if let Some(found) = snapshot
            .products
            .values()
            .find(|p| p.external_id.as_ref() == Some(ext))
        {
            return Some(found);
        }
    }
    let slug = catalog::slugify(row.title.as_deref()?);
    let legacy = catalog::legacy_slugify(row.title.as_deref()?);
    snapshot
        .products
        .values()
        .find(|p| p.slug == slug || p.slug == legacy)
}

/// A prévia: o que cada linha faria com a loja como ela está agora.
#[must_use]
pub fn plan(rows: &[Value], snapshot: &Snapshot) -> Vec<Planned> {
    let mut seen_skus = HashSet::new();
    let mut seen_external = HashSet::new();
    // Dados de produto já definidos por uma linha anterior do mesmo produto.
    let mut defined: HashMap<String, Row> = HashMap::new();
    let mut out = Vec::new();

    for (index, raw) in rows.iter().enumerate() {
        let (mut input, mut errors) = match serde_json::from_value::<Row>(raw.clone()) {
            Ok(row) => (normalize(row), Vec::new()),
            Err(e) => (
                normalize(Row {
                    sku: raw["sku"].as_str().unwrap_or_default().to_string(),
                    ..Row::default()
                }),
                vec![format!("unreadable row: {e}")],
            ),
        };
        if errors.is_empty() {
            errors = check(&mut input);
        }
        if !input.sku.is_empty() && !seen_skus.insert(input.sku.clone()) {
            errors.push("sku appears twice in this import".to_string());
        }
        if let Some(ext) = &input.external_id {
            let owner = snapshot.variant_external_ids.get(ext);
            if !seen_external.insert(ext.clone()) || owner.is_some_and(|sku| *sku != input.sku) {
                errors.push(format!("external_id '{ext}' belongs to another variant"));
            }
        }

        let variant = snapshot.variants.get(&input.sku);
        let product = match variant {
            Some(v) => snapshot.products.get(&v.product_id),
            None => existing_product(snapshot, &input),
        };
        let group = product
            .map(|p| format!("id:{}", p.id))
            .or_else(|| group_key(&input))
            .unwrap_or_default();

        let first = defined.get(&group);
        if let Some(first) = first {
            for (name, a, b) in [
                ("title", &first.title, &input.title),
                ("description", &first.description, &input.description),
                ("brand", &first.brand, &input.brand),
                ("ncm", &first.ncm, &input.ncm),
                ("origin_code", &first.origin_code, &input.origin_code),
            ] {
                if b.is_some() && a.is_some() && a != b {
                    errors.push(format!(
                        "{name} differs from another row of the same product"
                    ));
                }
            }
        }

        let mut changes = Map::new();
        let mut notes = Vec::new();
        let action = if let Some(variant) = variant {
            variant_diff(variant, &input, &mut changes);
            if let Some(product) = product {
                product_diff(
                    snapshot,
                    product,
                    &not_yet_defined(&input, first),
                    &mut changes,
                );
            }
            if input
                .stock_quantity
                .is_some_and(|s| s < variant.reserved_quantity)
            {
                errors.push(format!(
                    "stock_quantity cannot be lower than the {} units reserved",
                    variant.reserved_quantity
                ));
            }
            if changes.is_empty() {
                Action::Unchanged
            } else {
                Action::Update
            }
        } else {
            if input.price_cents.is_none() {
                errors.push("price_cents is required for a new variant".to_string());
            }
            if let Some(product) = product {
                notes.push(format!(
                    "adds a variant to the existing product '{}'",
                    product.title
                ));
                product_diff(
                    snapshot,
                    product,
                    &not_yet_defined(&input, first),
                    &mut changes,
                );
                Action::AddVariant
            } else if first.is_some() {
                Action::AddVariant
            } else {
                if input
                    .title
                    .as_deref()
                    .is_none_or(|t| catalog::slugify(t).is_empty())
                {
                    errors.push("title is required for a new product".to_string());
                }
                Action::CreateProduct
            }
        };

        notes.extend(warnings(&input, variant));
        let name = product
            .map(|p| p.title.clone())
            .or_else(|| input.title.clone())
            .or_else(|| first.and_then(|f| f.title.clone()))
            .unwrap_or_default();
        let refused = !errors.is_empty();
        let values = if !refused && matches!(action, Action::CreateProduct | Action::AddVariant) {
            new_values(&input)
        } else {
            Map::new()
        };
        if !refused && !group.is_empty() {
            match defined.get_mut(&group) {
                Some(known) => merge_product(known, &input),
                None => {
                    defined.insert(group.clone(), input.clone());
                }
            }
        }
        out.push(Planned {
            row: index + 1,
            sku: input.sku.clone(),
            action: if refused { Action::Refused } else { action },
            product: name,
            changes: if refused { Map::new() } else { changes },
            values,
            errors,
            warnings: notes,
            group,
            product_id: product.map(|p| p.id),
            variant_id: variant.map(|v| v.id),
            input,
        });
    }
    out
}

async fn snapshot(ctx: &AppContext, rows: &[Value]) -> Result<Snapshot> {
    let skus: Vec<String> = rows
        .iter()
        .filter_map(|r| r["sku"].as_str())
        .map(|s| s.trim().to_uppercase())
        .collect();
    let externals: Vec<String> = rows
        .iter()
        .filter_map(|r| r["external_id"].as_str())
        .map(|s| s.trim().to_string())
        .collect();
    let variants = product_variants::Entity::find()
        .filter(product_variants::Column::Sku.is_in(skus))
        .all(&ctx.db)
        .await?;
    let variant_external_ids = product_variants::Entity::find()
        .filter(product_variants::Column::ExternalId.is_in(externals))
        .all(&ctx.db)
        .await?
        .into_iter()
        .filter_map(|v| v.external_id.map(|e| (e, v.sku)))
        .collect();
    let all_products = products::Entity::find().all(&ctx.db).await?;
    let names: HashMap<Uuid, String> = collections::Entity::find()
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();
    let mut linked: HashMap<Uuid, Vec<String>> = HashMap::new();
    for link in collection_products::Entity::find().all(&ctx.db).await? {
        if let Some(name) = names.get(&link.collection_id) {
            linked
                .entry(link.product_id)
                .or_default()
                .push(name.clone());
        }
    }
    for list in linked.values_mut() {
        list.sort();
    }
    Ok(Snapshot {
        products: all_products.into_iter().map(|p| (p.id, p)).collect(),
        variants: variants.into_iter().map(|v| (v.sku.clone(), v)).collect(),
        product_collections: linked,
        variant_external_ids,
    })
}

/// Muda quando a prévia muda: aplicar exige o código da prévia que foi mostrada.
fn confirmation_code(planned: &[Planned]) -> String {
    let raw = serde_json::to_vec(planned).unwrap_or_default();
    format!("{:x}", Sha256::digest(raw))[..12].to_string()
}

fn summary(planned: &[Planned]) -> Value {
    let count = |a: &Action| planned.iter().filter(|p| p.action == *a).count();
    let mut new_collections: BTreeMap<String, String> = BTreeMap::new();
    for p in planned.iter().filter(|p| p.action != Action::Refused) {
        for name in p.input.collections.iter().flatten() {
            new_collections.insert(name.to_lowercase(), name.clone());
        }
    }
    json!({
        "rows": planned.len(),
        "new_products": count(&Action::CreateProduct),
        "new_variants": count(&Action::CreateProduct) + count(&Action::AddVariant),
        "updates": count(&Action::Update),
        "unchanged": count(&Action::Unchanged),
        "refused": count(&Action::Refused),
        "warnings": planned.iter().filter(|p| !p.warnings.is_empty()).count(),
        "collections_mentioned": new_collections.into_values().collect::<Vec<_>>(),
    })
}

fn rows_of(import: &catalog_imports::Model) -> Vec<Value> {
    import.rows.as_array().cloned().unwrap_or_default()
}

async fn find(ctx: &AppContext, id: Uuid) -> Result<catalog_imports::Model> {
    catalog_imports::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::NotFound)
}

fn header(import: &catalog_imports::Model) -> Value {
    json!({
        "import_id": import.id,
        "source": import.source,
        "status": import.status,
        "created_by": import.created_by,
        "created_at": import.created_at,
        "applied_at": import.applied_at,
    })
}

/// A importação com sua prévia (ou o resultado, depois de aplicada).
/// `filter`: `errors`, `warnings`, `create`, `update` ou `all`.
pub async fn view(ctx: &AppContext, id: Uuid, filter: Option<&str>, page: usize) -> Result<Value> {
    let import = find(ctx, id).await?;
    let mut out = header(&import);
    if import.status != "preview" {
        out["result"] = import.result.clone().unwrap_or_else(|| json!({}));
        return Ok(out);
    }
    let rows = rows_of(&import);
    let planned = plan(&rows, &snapshot(ctx, &rows).await?);
    out["summary"] = summary(&planned);
    out["confirmation_code"] = json!(confirmation_code(&planned));
    let selected: Vec<&Planned> = planned
        .iter()
        .filter(|p| match filter {
            Some("errors") => p.action == Action::Refused,
            Some("warnings") => !p.warnings.is_empty(),
            Some("create") => matches!(p.action, Action::CreateProduct | Action::AddVariant),
            Some("update") => p.action == Action::Update,
            Some(_) => true,
            None => p.action != Action::Unchanged,
        })
        .collect();
    // Sem filtro, problemas aparecem primeiro.
    let mut selected = selected;
    if filter.is_none() {
        selected.sort_by_key(|p| (p.errors.is_empty(), p.warnings.is_empty(), p.row));
    }
    let size = if filter.is_none() {
        PREVIEW_ROWS
    } else {
        PAGE_SIZE
    };
    let start = page.saturating_sub(1) * size;
    out["matching_rows"] = json!(selected.len());
    out["rows"] = json!(selected
        .into_iter()
        .skip(start)
        .take(size)
        .collect::<Vec<_>>());
    Ok(out)
}

fn check_batch(current: usize, rows: &[Value]) -> Result<()> {
    if rows.is_empty() || rows.len() > ROWS_PER_CALL {
        return Err(Error::BadRequest(format!(
            "send between 1 and {ROWS_PER_CALL} rows per call"
        )));
    }
    if current + rows.len() > ROWS_PER_IMPORT {
        return Err(Error::BadRequest(format!(
            "an import holds at most {ROWS_PER_IMPORT} rows; split the file"
        )));
    }
    Ok(())
}

/// Abre uma importação. Nada muda na loja.
pub async fn create(
    ctx: &AppContext,
    source: &str,
    rows: Vec<Value>,
    actor: &AuditActor,
) -> Result<Value> {
    let source = source.trim();
    if source.is_empty() || source.chars().count() > 200 {
        return Err(Error::BadRequest(
            "source is required (file name, at most 200 characters)".to_string(),
        ));
    }
    check_batch(0, &rows)?;
    let now = Utc::now().fixed_offset();
    let import = catalog_imports::ActiveModel {
        id: Set(Uuid::new_v4()),
        source: Set(source.to_string()),
        status: Set("preview".to_string()),
        rows: Set(Value::Array(rows)),
        result: Set(None),
        created_by: Set(actor.actor_label.chars().take(200).collect()),
        created_at: Set(now),
        updated_at: Set(now),
        applied_at: Set(None),
    }
    .insert(&ctx.db)
    .await?;
    view(ctx, import.id, None, 1).await
}

pub async fn append(ctx: &AppContext, id: Uuid, rows: Vec<Value>) -> Result<Value> {
    let txn = ctx.db.begin().await?;
    let import = catalog_imports::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    if import.status != "preview" {
        return Err(Error::BadRequest("this import is closed".to_string()));
    }
    let mut all = rows_of(&import);
    check_batch(all.len(), &rows)?;
    all.extend(rows);
    let mut active: catalog_imports::ActiveModel = import.into();
    active.rows = Set(Value::Array(all));
    active.updated_at = Set(Utc::now().fixed_offset());
    active.update(&txn).await?;
    txn.commit().await?;
    view(ctx, id, None, 1).await
}

pub async fn list(ctx: &AppContext) -> Result<Vec<Value>> {
    Ok(catalog_imports::Entity::find()
        .order_by_desc(catalog_imports::Column::CreatedAt)
        .limit(50)
        .all(&ctx.db)
        .await?
        .iter()
        .map(|import| {
            let mut out = header(import);
            out["row_count"] = json!(rows_of(import).len());
            out["result"] = import.result.clone().unwrap_or(Value::Null);
            out
        })
        .collect())
}

/// Quanto uma execução pode ficar parada antes de ser considerada interrompida.
const STALE_MINUTES: i64 = 15;
/// Quanto a chamada espera antes de responder que o trabalho continua.
const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Troca o estado só se ainda for o esperado, para duas chamadas não aplicarem juntas.
async fn claim(ctx: &AppContext, id: Uuid, from: &str, to: &str) -> Result<catalog_imports::Model> {
    let txn = ctx.db.begin().await?;
    let import = catalog_imports::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or_else(|| Error::NotFound)?;
    // Uma execução interrompida (servidor reiniciado) pode ser desfeita.
    let interrupted = from == "applied"
        && matches!(import.status.as_str(), "applying" | "reverting")
        && Utc::now().fixed_offset() - import.updated_at > chrono::Duration::minutes(STALE_MINUTES);
    if import.status != from && !interrupted {
        return Err(Error::BadRequest(format!(
            "this import is '{}', not '{from}'",
            import.status
        )));
    }
    let mut active: catalog_imports::ActiveModel = import.into();
    active.status = Set(to.to_string());
    active.updated_at = Set(Utc::now().fixed_offset());
    let saved = active.update(&txn).await?;
    txn.commit().await?;
    Ok(saved)
}

async fn finish(
    ctx: &AppContext,
    import: catalog_imports::Model,
    status: &str,
    result: Value,
    actor: &AuditActor,
) -> Result<()> {
    let id = import.id;
    let source = import.source.clone();
    let mut active: catalog_imports::ActiveModel = import.into();
    let now = Utc::now().fixed_offset();
    active.status = Set(status.to_string());
    active.result = Set(Some(result.clone()));
    active.updated_at = Set(now);
    if status == "applied" {
        active.applied_at = Set(Some(now));
    }
    active.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        actor,
        &format!("catalog_import.{status}"),
        "catalog_import",
        id.to_string(),
        json!({ "source": source, "result": result }),
    )
    .await?;
    Ok(())
}

struct Journal<'a> {
    ctx: &'a AppContext,
    import_id: Uuid,
    position: i32,
}

impl Journal<'_> {
    async fn record(
        &mut self,
        action: &str,
        product_id: Uuid,
        variant_id: Option<Uuid>,
        before: Value,
        after: Value,
    ) -> Result<()> {
        self.position += 1;
        catalog_import_changes::ActiveModel {
            id: Set(Uuid::new_v4()),
            import_id: Set(self.import_id),
            position: Set(self.position),
            action: Set(action.to_string()),
            product_id: Set(product_id),
            variant_id: Set(variant_id),
            before: Set(before),
            after: Set(after),
        }
        .insert(&self.ctx.db)
        .await?;
        Ok(())
    }
}

async fn collection_ids(
    ctx: &AppContext,
    names: &[String],
    actor: &AuditActor,
) -> Result<Vec<Uuid>> {
    let mut known = collection_service::list_collections(ctx).await?;
    let mut ids = Vec::new();
    for name in names {
        let slug = catalog::slugify(name);
        let found = known
            .iter()
            .find(|c| c.name.to_lowercase() == name.to_lowercase() || c.slug == slug)
            .map(|c| c.id);
        let id = match found {
            Some(id) => id,
            None => {
                let input = serde_json::from_value(json!({ "name": name }))?;
                let created = collection_service::create_collection(ctx, input, actor).await?;
                let id = created.id;
                known.push(created);
                id
            }
        };
        ids.push(id);
    }
    Ok(ids)
}

async fn linked_ids(ctx: &AppContext, product_id: Uuid) -> Result<Vec<Uuid>> {
    let mut ids: Vec<Uuid> = collection_products::Entity::find()
        .filter(collection_products::Column::ProductId.eq(product_id))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|l| l.collection_id)
        .collect();
    ids.sort();
    Ok(ids)
}

const PRODUCT_FIELDS: [&str; 8] = [
    "title",
    "description",
    "brand",
    "ncm",
    "origin_code",
    "product_external_id",
    "seo_title",
    "seo_description",
];

fn update_key(field: &str) -> &str {
    match field {
        "product_external_id" => "external_id",
        "variant_title" => "title",
        other => other,
    }
}

async fn update_existing(
    ctx: &AppContext,
    journal: &mut Journal<'_>,
    planned: &Planned,
    product_id: Uuid,
    actor: &AuditActor,
) -> Result<()> {
    let mut product = (Map::new(), Map::new(), Map::new());
    let mut variant = (Map::new(), Map::new(), Map::new());
    for (field, pair) in &planned.changes {
        if field == "add_collections" {
            continue;
        }
        let target = if PRODUCT_FIELDS.contains(&field.as_str()) {
            &mut product
        } else {
            &mut variant
        };
        target
            .0
            .insert(update_key(field).to_string(), pair[1].clone());
        target.1.insert(field.clone(), pair[0].clone());
        target.2.insert(field.clone(), pair[1].clone());
    }
    if let Some(pair) = planned.changes.get("add_collections") {
        let added: Vec<String> = serde_json::from_value(pair[1].clone())?;
        let before = linked_ids(ctx, product_id).await?;
        let mut after = before.clone();
        after.extend(collection_ids(ctx, &added, actor).await?);
        after.sort();
        after.dedup();
        product.0.insert("collection_ids".to_string(), json!(after));
        product
            .1
            .insert("collection_ids".to_string(), json!(before));
        product.2.insert("collection_ids".to_string(), json!(after));
    }
    if !product.0.is_empty() {
        let input = serde_json::from_value(Value::Object(product.0))?;
        catalog::update_product(ctx, product_id, input, actor).await?;
        journal
            .record(
                "update_product",
                product_id,
                None,
                Value::Object(product.1),
                Value::Object(product.2),
            )
            .await?;
    }
    if !variant.0.is_empty() {
        let Some(variant_id) = planned.variant_id else {
            return Ok(());
        };
        variant
            .0
            .insert("stock_reason".to_string(), json!("import"));
        let input = serde_json::from_value(Value::Object(variant.0))?;
        catalog::update_variant(ctx, product_id, variant_id, input, actor).await?;
        journal
            .record(
                "update_variant",
                product_id,
                Some(variant_id),
                Value::Object(variant.1),
                Value::Object(variant.2),
            )
            .await?;
    }
    Ok(())
}

async fn apply_row(
    ctx: &AppContext,
    journal: &mut Journal<'_>,
    planned: &Planned,
    merged: &HashMap<String, Row>,
    groups: &mut HashMap<String, Uuid>,
    actor: &AuditActor,
) -> Result<()> {
    let row = &planned.input;
    let product_id = match planned.action {
        Action::Unchanged | Action::Refused => return Ok(()),
        Action::Update => {
            let id = planned.product_id.ok_or_else(|| Error::NotFound)?;
            return update_existing(ctx, journal, planned, id, actor).await;
        }
        Action::AddVariant => {
            let id = planned
                .product_id
                .or_else(|| groups.get(&planned.group).copied())
                .ok_or_else(|| {
                    Error::BadRequest("the product of this row was not created".to_string())
                })?;
            if !planned.changes.is_empty() {
                update_existing(ctx, journal, planned, id, actor).await?;
            }
            id
        }
        Action::CreateProduct => {
            let data = merged.get(&planned.group).unwrap_or(row);
            let ids = match &data.collections {
                Some(names) => Some(collection_ids(ctx, names, actor).await?),
                None => None,
            };
            let input = serde_json::from_value(json!({
                "title": data.title,
                "description": data.description,
                "brand": data.brand,
                "ncm": data.ncm,
                "origin_code": data.origin_code,
                "external_id": data.product_external_id,
                "seo_title": data.seo_title,
                "seo_description": data.seo_description,
                "status": "draft",
                "collection_ids": ids,
            }))?;
            let created = catalog::create_product(ctx, input, actor).await?;
            groups.insert(planned.group.clone(), created.id);
            journal
                .record(
                    "create_product",
                    created.id,
                    None,
                    json!({}),
                    json!({ "title": created.title }),
                )
                .await?;
            created.id
        }
    };
    let mut input = serde_json::to_value(row)?;
    input["title"] = json!(row
        .variant_title
        .as_ref()
        .or(row.title.as_ref())
        .unwrap_or(&planned.product));
    let input = serde_json::from_value(input)?;
    let created = catalog::create_variant(ctx, product_id, input, actor).await?;
    journal
        .record(
            "create_variant",
            product_id,
            Some(created.id),
            json!({}),
            json!({ "sku": created.sku, "price_cents": created.price_cents, "stock_quantity": created.stock_quantity }),
        )
        .await?;
    Ok(())
}

async fn run(
    ctx: AppContext,
    import: catalog_imports::Model,
    planned: Vec<Planned>,
    actor: AuditActor,
) -> Result<()> {
    let mut journal = Journal {
        ctx: &ctx,
        import_id: import.id,
        position: 0,
    };
    let mut merged: HashMap<String, Row> = HashMap::new();
    for row in planned.iter().filter(|p| p.action != Action::Refused) {
        match merged.get_mut(&row.group) {
            Some(known) => merge_product(known, &row.input),
            None => {
                merged.insert(row.group.clone(), row.input.clone());
            }
        }
    }
    let mut groups = HashMap::new();
    let mut failed = Vec::new();
    let mut applied = 0;
    for (done, row) in planned.iter().enumerate() {
        if matches!(row.action, Action::Unchanged | Action::Refused) {
            continue;
        }
        match apply_row(&ctx, &mut journal, row, &merged, &mut groups, &actor).await {
            Ok(()) => applied += 1,
            Err(err) => {
                failed.push(json!({ "row": row.row, "sku": row.sku, "error": err.to_string() }))
            }
        }
        // Sinal de vida, para a execução não ser tomada como interrompida.
        if done % 100 == 99 {
            touch(&ctx, import.id).await?;
        }
    }
    let mut result = summary(&planned);
    result["applied_rows"] = json!(applied);
    result["failed"] = json!(failed);
    finish(&ctx, import, "applied", result, &actor).await
}

async fn touch(ctx: &AppContext, id: Uuid) -> Result<()> {
    let active = catalog_imports::ActiveModel {
        id: sea_orm::ActiveValue::Unchanged(id),
        updated_at: Set(Utc::now().fixed_offset()),
        ..Default::default()
    };
    active.update(&ctx.db).await?;
    Ok(())
}

/// Espera um pouco pelo trabalho; se for longo, ele continua e o estado é consultado depois.
async fn wait_for(task: tokio::task::JoinHandle<Result<()>>) -> Result<()> {
    match tokio::time::timeout(WAIT, task).await {
        Ok(joined) => joined.map_err(|e| Error::string(&format!("import task failed: {e}")))?,
        Err(_) => Ok(()),
    }
}

/// Aplica a prévia confirmada. Linhas recusadas ficam de fora; uma falha não interrompe as outras.
pub async fn apply(ctx: &AppContext, id: Uuid, code: &str, actor: &AuditActor) -> Result<Value> {
    let import = find(ctx, id).await?;
    let rows = rows_of(&import);
    let planned = plan(&rows, &snapshot(ctx, &rows).await?);
    if code.trim() != confirmation_code(&planned) {
        return Err(Error::BadRequest(
            "the confirmation code does not match the current preview; get the preview again and show it to the owner".to_string(),
        ));
    }
    if planned
        .iter()
        .all(|p| matches!(p.action, Action::Unchanged | Action::Refused))
    {
        return Err(Error::BadRequest("there is nothing to apply".to_string()));
    }
    let import = claim(ctx, id, "preview", "applying").await?;
    wait_for(tokio::spawn(run(
        ctx.clone(),
        import,
        planned,
        actor.clone(),
    )))
    .await?;
    view(ctx, id, None, 1).await
}

/// `""` limpa um campo opcional no cadastro; preço anterior usa zero e custo aceita nulo.
fn restore_value(field: &str, before: &Value) -> Value {
    match (field, before) {
        ("compare_at_price_cents", Value::Null) => json!(0),
        ("cost_cents", _) => before.clone(),
        (_, Value::Null) => json!(""),
        _ => before.clone(),
    }
}

/// Só volta o que ainda está como a importação deixou: edições e vendas posteriores ficam.
fn restorable(
    current: &Value,
    before: &Value,
    after: &Value,
    kept: &mut Vec<String>,
) -> Map<String, Value> {
    let mut patch = Map::new();
    for (field, wanted) in after.as_object().into_iter().flatten() {
        let now = &current[update_key(field)];
        let same = match field.as_str() {
            "brand" => {
                now.as_str().map(str::to_lowercase) == wanted.as_str().map(str::to_lowercase)
            }
            _ => now == wanted,
        };
        if same {
            patch.insert(
                update_key(field).to_string(),
                restore_value(field, &before[field]),
            );
        } else {
            kept.push(field.clone());
        }
    }
    patch
}

async fn revert_change(
    ctx: &AppContext,
    change: &catalog_import_changes::Model,
    created: &HashMap<Uuid, usize>,
    actor: &AuditActor,
) -> Result<Vec<String>> {
    let mut kept = Vec::new();
    let own_product = created.get(&change.product_id);
    match change.action.as_str() {
        "create_product" => {
            let product = catalog::get_product_by_id(ctx, change.product_id).await?;
            let current = serde_json::to_value(&product)?;
            if current["status"] != "draft" {
                return Err(Error::BadRequest(
                    "the product was published after the import".to_string(),
                ));
            }
            if product_variants::Entity::find()
                .filter(product_variants::Column::ProductId.eq(change.product_id))
                .all(&ctx.db)
                .await?
                .len()
                > own_product.copied().unwrap_or(0)
            {
                return Err(Error::BadRequest(
                    "variants were added after the import".to_string(),
                ));
            }
            catalog::delete_product(ctx, change.product_id, actor).await?;
        }
        // As variantes de um produto criado aqui saem junto com ele.
        "create_variant" if own_product.is_some() => {}
        "create_variant" => {
            let variant_id = change.variant_id.ok_or_else(|| Error::NotFound)?;
            let variant = product_variants::Entity::find_by_id(variant_id)
                .one(&ctx.db)
                .await?
                .ok_or_else(|| Error::NotFound)?;
            let current = serde_json::to_value(&variant)?;
            if ["price_cents", "stock_quantity"]
                .iter()
                .any(|f| current[*f] != change.after[*f])
            {
                return Err(Error::BadRequest(
                    "the variant changed after the import".to_string(),
                ));
            }
            catalog::delete_variant(ctx, change.product_id, variant_id, actor).await?;
        }
        "update_product" => {
            let product = catalog::get_product_by_id(ctx, change.product_id).await?;
            let mut current = serde_json::to_value(&product)?;
            current["collection_ids"] = json!(linked_ids(ctx, change.product_id).await?);
            let patch = restorable(&current, &change.before, &change.after, &mut kept);
            if !patch.is_empty() {
                let input = serde_json::from_value(Value::Object(patch))?;
                catalog::update_product(ctx, change.product_id, input, actor).await?;
            }
        }
        "update_variant" => {
            let variant_id = change.variant_id.ok_or_else(|| Error::NotFound)?;
            let variant = product_variants::Entity::find_by_id(variant_id)
                .one(&ctx.db)
                .await?
                .ok_or_else(|| Error::NotFound)?;
            let current = serde_json::to_value(&variant)?;
            let mut patch = restorable(&current, &change.before, &change.after, &mut kept);
            if !patch.is_empty() {
                patch.insert("stock_reason".to_string(), json!("import_revert"));
                let input = serde_json::from_value(Value::Object(patch))?;
                catalog::update_variant(ctx, change.product_id, variant_id, input, actor).await?;
            }
        }
        _ => {}
    }
    Ok(kept)
}

/// Desfaz uma importação aplicada, da última mudança para a primeira.
pub async fn revert(ctx: &AppContext, id: Uuid, actor: &AuditActor) -> Result<Value> {
    let import = claim(ctx, id, "applied", "reverting").await?;
    wait_for(tokio::spawn(run_revert(ctx.clone(), import, actor.clone()))).await?;
    view(ctx, id, None, 1).await
}

async fn run_revert(
    ctx: AppContext,
    import: catalog_imports::Model,
    actor: AuditActor,
) -> Result<()> {
    let id = import.id;
    let changes = catalog_import_changes::Entity::find()
        .filter(catalog_import_changes::Column::ImportId.eq(id))
        .order_by_desc(catalog_import_changes::Column::Position)
        .all(&ctx.db)
        .await?;
    let mut created: HashMap<Uuid, usize> = changes
        .iter()
        .filter(|c| c.action == "create_product")
        .map(|c| (c.product_id, 0))
        .collect();
    for change in changes.iter().filter(|c| c.action == "create_variant") {
        if let Some(count) = created.get_mut(&change.product_id) {
            *count += 1;
        }
    }
    let mut reverted = 0;
    let mut kept = Vec::new();
    for change in &changes {
        match revert_change(&ctx, change, &created, &actor).await {
            Ok(fields) if fields.is_empty() => reverted += 1,
            Ok(fields) => kept.push(json!({ "product_id": change.product_id, "variant_id": change.variant_id, "reason": format!("changed after the import: {}", fields.join(", ")) })),
            Err(err) => kept.push(json!({ "product_id": change.product_id, "variant_id": change.variant_id, "reason": err.to_string() })),
        }
    }
    let mut result = import.result.clone().unwrap_or_else(|| json!({}));
    result["reverted_changes"] = json!(reverted);
    result["kept"] = json!(kept);
    finish(&ctx, import, "reverted", result, &actor).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Snapshot {
        let now = Utc::now().fixed_offset();
        let product = products::Model {
            id: Uuid::new_v4(),
            title: "Mug".into(),
            slug: "mug".into(),
            description: None,
            brand: None,
            manufacturer_id: None,
            ncm: None,
            origin_code: None,
            external_id: None,
            seo_title: None,
            seo_description: None,
            status: "active".into(),
            product_type: "physical".to_string(),
            affiliate_url: None,
            subscription_only: false,
            price_on_request: false,
            license_mode: "none".to_string(),
            metadata: json!({}),
            created_at: now,
            updated_at: now,
        };
        let variant = product_variants::Model {
            id: Uuid::new_v4(),
            product_id: product.id,
            sku: "MUG-1".into(),
            title: "Blue".into(),
            price_cents: 1000,
            compare_at_price_cents: None,
            cost_cents: Some(400),
            gtin: None,
            external_id: None,
            stock_quantity: 5,
            reserved_quantity: 2,
            weight_grams: 0,
            length_cm: 0,
            width_cm: 0,
            height_cm: 0,
            image_url: None,
            attributes: json!({}),
            created_at: now,
            updated_at: now,
        };
        Snapshot {
            products: [(product.id, product)].into(),
            variants: [("MUG-1".to_string(), variant)].into(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn rows_become_new_products_variants_and_updates() {
        let rows = vec![
            json!({ "sku": "mug-1", "price_cents": 1200 }),
            json!({ "sku": "MUG-2", "title": "Mug", "price_cents": 1100 }),
            json!({ "sku": "PLATE-S", "title": "Plate", "variant_title": "S", "price_cents": 900 }),
            json!({ "sku": "PLATE-L", "title": "Plate", "variant_title": "L", "price_cents": 1900 }),
            json!({ "sku": "MUG-1" }),
        ];
        let got = plan(&rows, &store());
        let actions: Vec<_> = got.iter().map(|p| p.action.clone()).collect();
        assert_eq!(
            actions,
            [
                Action::Update,
                Action::AddVariant,
                Action::CreateProduct,
                Action::AddVariant,
                Action::Refused
            ]
        );
        assert_eq!(got[0].changes["price_cents"], json!([1000, 1200]));
        assert_eq!(got[2].values["price_cents"], 900);
    }

    #[test]
    fn bad_rows_are_refused_with_a_reason() {
        let rows = vec![
            json!({ "sku": "X", "title": "X" }),
            json!({ "sku": "Y", "price_cents": 1 }),
            json!({ "sku": "Z", "title": "Z", "price": "9,90" }),
            json!({ "sku": "MUG-1", "stock_quantity": 1 }),
            json!({ "sku": "W", "title": "W", "price_cents": -1 }),
        ];
        let got = plan(&rows, &store());
        assert!(got
            .iter()
            .all(|p| p.action == Action::Refused && !p.errors.is_empty()));
    }

    #[test]
    fn same_values_change_nothing_and_codes_follow_the_preview() {
        let snapshot = store();
        let same = plan(
            &[json!({ "sku": "MUG-1", "price_cents": 1000, "description": "" })],
            &snapshot,
        );
        assert_eq!(same[0].action, Action::Unchanged);
        let other = plan(&[json!({ "sku": "MUG-1", "price_cents": 300 })], &snapshot);
        assert!(other[0].warnings.iter().any(|w| w.contains("below cost")));
        assert_ne!(confirmation_code(&same), confirmation_code(&other));
    }

    #[test]
    fn revert_keeps_later_edits() {
        let mut kept = Vec::new();
        let patch = restorable(
            &json!({ "price_cents": 1200, "stock_quantity": 3, "gtin": "x" }),
            &json!({ "price_cents": 1000, "stock_quantity": 5, "gtin": null }),
            &json!({ "price_cents": 1200, "stock_quantity": 9, "gtin": "x" }),
            &mut kept,
        );
        assert_eq!(patch["price_cents"], 1000);
        assert_eq!(patch["gtin"], "");
        assert_eq!(kept, ["stock_quantity"]);
    }
}
