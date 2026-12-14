//! Armazenamento chave-valor isolado por plugin. O plugin nunca escolhe a tabela nem o
//! `plugin_id`: quem chama é sempre o núcleo, em nome de um plugin já identificado.

use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseBackend, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, Statement, TransactionTrait,
};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    models::plugin_data::{self, Column},
    plugins::crypto,
};

pub const MAX_KEY_CHARS: usize = 120;
pub const MAX_VALUE_BYTES: usize = 64 * 1024;
pub const MAX_KEYS: i64 = 2000;
pub const LIST_LIMIT: u64 = 200;
/// Cota padrão quando o manifest não diz quanto precisa.
pub const DEFAULT_QUOTA_KB: u32 = 1024;
pub const MAX_QUOTA_KB: u32 = 10_240;

pub fn validate_key(key: &str) -> Result<()> {
    let ok = !key.is_empty()
        && key.chars().count() <= MAX_KEY_CHARS
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-' | '/'));
    if ok {
        Ok(())
    } else {
        Err(Error::BadRequest(format!(
            "storage key must have 1 to {MAX_KEY_CHARS} characters: letters, digits and : _ . - /"
        )))
    }
}

/// Values under this prefix, such as OAuth tokens, are encrypted in the database.
const SECRET_PREFIX: &str = "secret:";

fn seal(key: &str, value: Value) -> Result<Value> {
    if !key.starts_with(SECRET_PREFIX) {
        return Ok(value);
    }
    Ok(serde_json::json!({ "sealed": crypto::encrypt_config(&value)? }))
}

fn open(key: &str, value: Value) -> Result<Value> {
    if !key.starts_with(SECRET_PREFIX) {
        return Ok(value);
    }
    crypto::decrypt_config(value["sealed"].as_str().unwrap_or_default())
}

pub async fn get(db: &DatabaseConnection, plugin_id: Uuid, key: &str) -> Result<Option<Value>> {
    validate_key(key)?;
    plugin_data::Entity::find_by_id((plugin_id, key.to_string()))
        .one(db)
        .await?
        .map(|row| open(key, row.value))
        .transpose()
}

/// Grava ou troca um valor, respeitando a cota do plugin. A trava por plugin impede que duas
/// gravações ao mesmo tempo passem juntas do limite.
pub async fn set(
    db: &DatabaseConnection,
    plugin_id: Uuid,
    key: &str,
    value: Value,
    quota_bytes: i64,
) -> Result<()> {
    validate_key(key)?;
    let body = serde_json::to_vec(&value)?;
    if body.len() > MAX_VALUE_BYTES {
        return Err(Error::BadRequest(format!(
            "storage value must have at most {MAX_VALUE_BYTES} bytes"
        )));
    }
    let size = (body.len() + key.len()) as i64;
    let value = seal(key, value)?;

    let txn = db.begin().await?;
    txn.execute_raw(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))",
        vec![plugin_id.to_string().into()],
    ))
    .await?;

    let others = txn
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT COALESCE(SUM(size_bytes), 0)::bigint AS bytes, COUNT(*)::bigint AS keys \
             FROM plugin_data WHERE plugin_id = $1 AND key <> $2",
            vec![plugin_id.into(), key.into()],
        ))
        .await?
        .ok_or_else(|| Error::string("storage usage query returned no row"))?;
    let used: i64 = others.try_get("", "bytes")?;
    let keys: i64 = others.try_get("", "keys")?;
    if used + size > quota_bytes {
        return Err(Error::BadRequest(format!(
            "storage quota of {} KB reached",
            quota_bytes / 1024
        )));
    }
    if keys >= MAX_KEYS {
        return Err(Error::BadRequest(format!(
            "storage is limited to {MAX_KEYS} keys"
        )));
    }

    let now = Utc::now().fixed_offset();
    match plugin_data::Entity::find_by_id((plugin_id, key.to_string()))
        .one(&txn)
        .await?
    {
        Some(existing) => {
            let mut row: plugin_data::ActiveModel = existing.into();
            row.value = Set(value);
            row.size_bytes = Set(size as i32);
            row.updated_at = Set(now);
            row.update(&txn).await?;
        }
        None => {
            plugin_data::ActiveModel {
                plugin_id: Set(plugin_id),
                key: Set(key.to_string()),
                value: Set(value),
                size_bytes: Set(size as i32),
                updated_at: Set(now),
            }
            .insert(&txn)
            .await?;
        }
    }
    txn.commit().await?;
    Ok(())
}

pub async fn delete(db: &DatabaseConnection, plugin_id: Uuid, key: &str) -> Result<bool> {
    validate_key(key)?;
    let res = plugin_data::Entity::delete_by_id((plugin_id, key.to_string()))
        .exec(db)
        .await?;
    Ok(res.rows_affected > 0)
}

/// Até `LIST_LIMIT` entradas cuja chave começa com `prefix`, em ordem de chave.
pub async fn list(
    db: &DatabaseConnection,
    plugin_id: Uuid,
    prefix: &str,
) -> Result<Vec<(String, Value)>> {
    if !prefix.is_empty() {
        validate_key(prefix)?;
    }
    let mut query = plugin_data::Entity::find().filter(Column::PluginId.eq(plugin_id));
    if !prefix.is_empty() {
        query = query.filter(Column::Key.starts_with(prefix));
    }
    query
        .order_by_asc(Column::Key)
        .limit(LIST_LIMIT)
        .all(db)
        .await?
        .into_iter()
        .map(|row| {
            let value = open(&row.key, row.value)?;
            Ok((row.key, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_secret_keys_are_encrypted() {
        let token = serde_json::json!({ "refresh_token": "abc" });
        let sealed = seal("secret:oauth", token.clone()).unwrap();
        assert!(!sealed.to_string().contains("abc"));
        assert_eq!(open("secret:oauth", sealed).unwrap(), token);
        assert_eq!(seal("cursor", token.clone()).unwrap(), token);
    }

    #[test]
    fn keys_allow_a_small_safe_alphabet() {
        for ok in ["cursor", "cart:1234", "a/b-c_d.e", &"k".repeat(MAX_KEY_CHARS)] {
            assert!(validate_key(ok).is_ok(), "{ok}");
        }
        for bad in ["", "has space", "quote'", "semi;colon", "%", &"k".repeat(MAX_KEY_CHARS + 1)] {
            assert!(validate_key(bad).is_err(), "{bad}");
        }
    }
}
