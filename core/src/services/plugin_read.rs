//! Leitura de dados da loja para plugins. O plugin nunca recebe SQL nem uma conexão: pede uma
//! visão pronta e o núcleo decide o que entra nela.

use chrono::{DateTime, Duration, FixedOffset, Utc};
use loco_rs::prelude::*;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use uuid::Uuid;
use serde_json::{json, Value};

/// Recursos que um plugin pode pedir em `capabilities.read`.
pub const READ_RESOURCES: [&str; 3] = ["carts", "orders", "products"];

pub const DEFAULT_IDLE_MINUTES: i64 = 60;
pub const MAX_IDLE_MINUTES: i64 = 60 * 24 * 30;
pub const DEFAULT_LIMIT: i64 = 50;
pub const MAX_LIMIT: i64 = 100;
/// Tamanho máximo dos registros de uma página de pedidos ou produtos. A página fecha antes do
/// `limit` quando passa disso (sempre vem ao menos um registro).
pub const MAX_PAGE_BYTES: usize = 256 * 1024;

const ABANDONED_CARTS_SQL: &str = r#"
WITH consent AS (
    SELECT DISTINCT ON (customer_id) customer_id, opted_in
    FROM marketing_opt_ins
    WHERE customer_id IS NOT NULL
    ORDER BY customer_id, created_at DESC
)
SELECT c.id::text AS cart_id,
       u.id::text AS customer_id,
       u.name AS customer_name,
       u.email AS customer_email,
       c.currency AS currency,
       to_char(GREATEST(c.updated_at, MAX(ci.updated_at)) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS"Z"') AS last_activity_at,
       COALESCE(SUM(ci.quantity::bigint * ci.unit_price_cents), 0)::bigint AS subtotal_cents,
       json_agg(json_build_object(
           'sku', v.sku,
           'product', p.title,
           'variant', v.title,
           'quantity', ci.quantity,
           'unit_price_cents', ci.unit_price_cents
       ) ORDER BY ci.created_at) AS items
FROM carts c
JOIN users u ON u.id = c.customer_id
JOIN consent k ON k.customer_id = u.id AND k.opted_in
JOIN cart_items ci ON ci.cart_id = c.id
JOIN product_variants v ON v.id = ci.variant_id
JOIN products p ON p.id = v.product_id
WHERE u.is_active
  AND u.role = 'customer'
  AND u.email NOT LIKE '%@deleted.invalid'
  AND p.product_type <> 'affiliate'
GROUP BY c.id, u.id
HAVING GREATEST(c.updated_at, MAX(ci.updated_at)) < $1
ORDER BY GREATEST(c.updated_at, MAX(ci.updated_at)) DESC
LIMIT $2
"#;

fn check_limit(limit: Option<i64>) -> Result<i64> {
    let limit = limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(Error::BadRequest(format!("limit must be between 1 and {MAX_LIMIT}")));
    }
    Ok(limit)
}

/// Carrinhos parados há pelo menos `idle_minutes`, só de clientes com o aceite de marketing
/// ligado na conta. Carrinho vazio, cliente sem conta e conta apagada não entram.
pub async fn abandoned_carts(
    db: &DatabaseConnection,
    idle_minutes: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<Value>> {
    let idle = idle_minutes.unwrap_or(DEFAULT_IDLE_MINUTES);
    if !(1..=MAX_IDLE_MINUTES).contains(&idle) {
        return Err(Error::BadRequest(format!(
            "idle_minutes must be between 1 and {MAX_IDLE_MINUTES}"
        )));
    }
    let limit = check_limit(limit)?;
    let before = (Utc::now() - Duration::minutes(idle)).fixed_offset();
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            ABANDONED_CARTS_SQL,
            [before.into(), limit.into()],
        ))
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(json!({
                "cart_id": row.try_get::<String>("", "cart_id")?,
                "customer": {
                    "id": row.try_get::<String>("", "customer_id")?,
                    "name": row.try_get::<String>("", "customer_name")?,
                    "email": row.try_get::<String>("", "customer_email")?,
                },
                "currency": row.try_get::<String>("", "currency")?,
                "last_activity_at": row.try_get::<String>("", "last_activity_at")?,
                "subtotal_cents": row.try_get::<i64>("", "subtotal_cents")?,
                "items": row.try_get::<Value>("", "items")?,
            }))
        })
        .collect()
}

const CUSTOMER_CART_SQL: &str = r#"
SELECT c.id::text AS cart_id,
       c.currency AS currency,
       to_char(GREATEST(c.updated_at, MAX(ci.updated_at)) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS"Z"') AS last_activity_at,
       COALESCE(SUM(ci.quantity::bigint * ci.unit_price_cents), 0)::bigint AS subtotal_cents,
       json_agg(json_build_object(
           'sku', v.sku,
           'product', p.title,
           'variant', v.title,
           'quantity', ci.quantity,
           'unit_price_cents', ci.unit_price_cents
       ) ORDER BY ci.created_at) AS items,
       COALESCE((SELECT k.opted_in FROM marketing_opt_ins k
                 WHERE k.customer_id = c.customer_id
                 ORDER BY k.created_at DESC LIMIT 1), false) AS marketing_consent
FROM carts c
JOIN cart_items ci ON ci.cart_id = c.id
JOIN product_variants v ON v.id = ci.variant_id
JOIN products p ON p.id = v.product_id
WHERE c.customer_id = $1
  AND p.product_type <> 'affiliate'
GROUP BY c.id
ORDER BY GREATEST(c.updated_at, MAX(ci.updated_at)) DESC
LIMIT 1
"#;

/// O carrinho atual de um cliente, para a equipe da loja ver na tela dele. É dado operacional da
/// própria loja, então não filtra por marketing; o aceite de marketing vai junto para o plugin decidir
/// se pode contatar ou exportar. `None` quando o cliente não tem carrinho com itens.
pub async fn customer_cart(db: &DatabaseConnection, customer_id: Uuid) -> Result<Option<Value>> {
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            CUSTOMER_CART_SQL,
            [customer_id.into()],
        ))
        .await?;
    row.map(|row| {
        Ok(json!({
            "cart_id": row.try_get::<String>("", "cart_id")?,
            "currency": row.try_get::<String>("", "currency")?,
            "last_activity_at": row.try_get::<String>("", "last_activity_at")?,
            "subtotal_cents": row.try_get::<i64>("", "subtotal_cents")?,
            "items": row.try_get::<Value>("", "items")?,
            "marketing_consent": row.try_get::<bool>("", "marketing_consent")?,
        }))
    })
    .transpose()
}

// Só as colunas listadas saem daqui: nada de nome, e-mail, endereço, documento, dados de pagamento,
// código de cupom ou custo.
const ORDERS_SQL: &str = r#"
SELECT o.id::text AS id,
       to_char(o.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS position,
       json_build_object(
           'order_id', o.id,
           'order_number', o.order_number,
           'status', o.status,
           'customer_id', o.customer_id,
           'payment_method', o.payment_method,
           'subtotal_cents', o.subtotal_cents,
           'shipping_cents', o.shipping_cents,
           'discount_cents', o.discount_cents,
           'installment_fee_cents', o.installment_fee_cents,
           'total_cents', o.total_cents,
           'created_at', to_char(o.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
           'updated_at', to_char(o.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
           'item_count', (SELECT COUNT(*) FROM order_items i WHERE i.order_id = o.id),
           'items', COALESCE((SELECT json_agg(line) FROM (
               SELECT i.variant_id, v.product_id, i.sku_snapshot AS sku,
                      i.title_snapshot AS title, i.quantity, i.unit_price_cents
               FROM order_items i
               LEFT JOIN product_variants v ON v.id = i.variant_id
               WHERE i.order_id = o.id
               ORDER BY i.created_at, i.id
               LIMIT 200
           ) line), '[]'::json)
       ) AS body
FROM orders o
WHERE (o.created_at, o.id) > ($1, $2)
ORDER BY o.created_at, o.id
LIMIT $3
"#;

const PRODUCTS_SQL: &str = r#"
SELECT p.id::text AS id,
       to_char(p.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS position,
       json_build_object(
           'product_id', p.id,
           'title', p.title,
           'slug', p.slug,
           'brand', p.brand,
           'status', p.status,
           'product_type', p.product_type,
           'price_on_request', p.price_on_request,
           'created_at', to_char(p.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
           'updated_at', to_char(p.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
           'variant_count', (SELECT COUNT(*) FROM product_variants v WHERE v.product_id = p.id),
           'variants', COALESCE((SELECT json_agg(line) FROM (
               SELECT v.id AS variant_id, v.sku, v.title, v.gtin, v.price_cents,
                      v.compare_at_price_cents, v.stock_quantity
               FROM product_variants v
               WHERE v.product_id = p.id
               ORDER BY v.created_at, v.id
               LIMIT 200
           ) line), '[]'::json)
       ) AS body
FROM products p
WHERE (p.created_at, p.id) > ($1, $2)
ORDER BY p.created_at, p.id
LIMIT $3
"#;

/// Uma página de registros, do mais antigo para o mais novo.
#[derive(Debug)]
pub struct Page {
    pub records: Vec<Value>,
    /// Posição depois do último registro entregue; o plugin pode guardá-la e retomar depois.
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

fn parse_cursor(cursor: Option<&str>) -> Result<(DateTime<FixedOffset>, Uuid)> {
    let Some(cursor) = cursor else {
        return Ok((DateTime::UNIX_EPOCH.fixed_offset(), Uuid::nil()));
    };
    cursor
        .split_once('|')
        .and_then(|(at, id)| {
            Some((DateTime::parse_from_rfc3339(at).ok()?, Uuid::parse_str(id).ok()?))
        })
        .ok_or_else(|| Error::BadRequest("invalid cursor".into()))
}

async fn page(
    db: &DatabaseConnection,
    sql: &str,
    cursor: Option<&str>,
    limit: Option<i64>,
) -> Result<Page> {
    let limit = check_limit(limit)?;
    let (after, after_id) = parse_cursor(cursor)?;
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            // Um a mais, só para saber se há próxima página.
            [after.into(), after_id.into(), (limit + 1).into()],
        ))
        .await?;
    let mut out = Page {
        records: Vec::new(),
        next_cursor: cursor.map(str::to_string),
        has_more: false,
    };
    let mut bytes = 0;
    for row in rows {
        let body: Value = row.try_get("", "body")?;
        bytes += body.to_string().len();
        if out.records.len() as i64 == limit || (bytes > MAX_PAGE_BYTES && !out.records.is_empty()) {
            out.has_more = true;
            break;
        }
        out.next_cursor = Some(format!(
            "{}|{}",
            row.try_get::<String>("", "position")?,
            row.try_get::<String>("", "id")?
        ));
        out.records.push(body);
    }
    Ok(out)
}

/// Pedidos da loja, sem dados pessoais (só o id interno do cliente).
pub async fn orders(db: &DatabaseConnection, cursor: Option<&str>, limit: Option<i64>) -> Result<Page> {
    page(db, ORDERS_SQL, cursor, limit).await
}

/// Produtos e variações, inclusive rascunhos, sem o custo.
pub async fn products(db: &DatabaseConnection, cursor: Option<&str>, limit: Option<i64>) -> Result<Page> {
    page(db, PRODUCTS_SQL, cursor, limit).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips_and_garbage_is_refused() {
        let id = Uuid::new_v4();
        let (at, parsed) = parse_cursor(Some(&format!("2026-01-02T03:04:05.000006Z|{id}"))).unwrap();
        assert_eq!(parsed, id);
        assert_eq!(at.timestamp_subsec_micros(), 6);
        assert_eq!(parse_cursor(None).unwrap().1, Uuid::nil());
        for bad in ["", "x", "2026-01-02T03:04:05Z|nope", "nope|00000000-0000-0000-0000-000000000000"] {
            assert!(parse_cursor(Some(bad)).is_err(), "{bad}");
        }
    }
}
