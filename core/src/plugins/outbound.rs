//! Controle do que sai da loja por plugins. O núcleo substitui a função `http_request` do
//! sandbox: só chama hosts liberados, não segue redirecionamento para fora deles e registra
//! destino e tamanho de cada requisição. Nunca registra caminho, query, cabeçalhos nem corpo.

use std::{
    io::Read,
    time::{Duration, Instant},
};

use extism::{CurrentPlugin, Function, UserData, Val, ValType};
use loco_rs::{Error, Result};
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::plugins::manifest::PluginManifest;

const BLOCKED_METADATA_HOSTS: [&str; 4] = [
    "169.254.169.254",
    "metadata.google.internal",
    "metadata.goog",
    "100.100.100.200",
];
const MAX_REQUESTS_PER_RUN: usize = 500;
const MAX_REDIRECTS: usize = 5;
const MAX_RESPONSE_BYTES: u64 = 50 * 1024 * 1024;
/// Por quanto tempo o registro fica guardado.
pub const RETENTION_DAYS: i32 = 90;
const ENV_NAMESPACE: &str = "extism:host/env";

/// Para onde uma execução de plugin pode falar, e onde anotar o que falou.
#[derive(Clone)]
pub struct Egress {
    db: DatabaseConnection,
    slug: String,
    hosts: Vec<String>,
    /// Plugin que lê dados da loja: sem curinga, cada host tem de estar escrito e aprovado.
    exact: bool,
}

/// Hosts que o lojista aceitou ao ligar o plugin; vazio se nunca ligou.
pub async fn approved_hosts(db: &DatabaseConnection, plugin_id: Uuid) -> Result<Vec<String>> {
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT approved_hosts FROM plugins WHERE id = $1",
            vec![plugin_id.into()],
        ))
        .await?;
    let value: Option<Value> = match row {
        Some(row) => row.try_get("", "approved_hosts")?,
        None => None,
    };
    Ok(value
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

/// Grava a aprovação: ligar o plugin aceita os hosts que o manifest pede.
pub async fn approve_hosts(db: &DatabaseConnection, plugin_id: Uuid, hosts: &[String]) -> Result<()> {
    db.execute_raw(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE plugins SET approved_hosts = $2 WHERE id = $1",
        vec![plugin_id.into(), json!(hosts).into()],
    ))
    .await?;
    Ok(())
}

fn hostname(entry: &str) -> String {
    entry.split(':').next().unwrap_or(entry).trim().to_ascii_lowercase()
}

pub(crate) fn keep_only(hosts: Vec<String>, allowed: &[String]) -> Vec<String> {
    let allowed: Vec<String> = allowed.iter().map(|h| hostname(h)).collect();
    hosts.into_iter().filter(|h| allowed.contains(&hostname(h))).collect()
}

impl Egress {
    pub(crate) fn new(db: DatabaseConnection, slug: &str, hosts: Vec<String>, exact: bool) -> Self {
        let hosts = hosts
            .iter()
            .map(|h| hostname(h))
            .filter(|h| !h.is_empty() && !BLOCKED_METADATA_HOSTS.contains(&h.as_str()))
            .collect();
        Self { db, slug: slug.to_string(), hosts, exact }
    }

    /// Para o plugin instalado: quem lê dados da loja fica só com os hosts aprovados.
    pub async fn for_plugin(
        db: &DatabaseConnection,
        plugin_id: Uuid,
        slug: &str,
        manifest: &PluginManifest,
        hosts: Vec<String>,
    ) -> Result<Self> {
        let reads = !manifest.read_resources().is_empty();
        let hosts = if reads {
            keep_only(hosts, &approved_hosts(db, plugin_id).await?)
        } else {
            hosts
        };
        Ok(Self::new(db.clone(), slug, hosts, reads))
    }

    fn allows(&self, host: &str) -> bool {
        if BLOCKED_METADATA_HOSTS.contains(&host) {
            return false;
        }
        self.hosts.iter().any(|allowed| {
            if self.exact {
                return allowed == host;
            }
            match glob::Pattern::new(allowed) {
                Ok(pattern) => pattern.matches(host),
                Err(_) => allowed == host,
            }
        })
    }
}

/// Uma requisição, como vai para o registro.
pub(crate) struct Entry {
    method: String,
    host: String,
    port: Option<i32>,
    request_bytes: i64,
    response_bytes: i64,
    status: Option<i32>,
    outcome: &'static str,
}

pub(crate) struct HttpState {
    egress: Egress,
    deadline: Instant,
    status: u16,
    entries: Vec<Entry>,
}

pub(crate) type SharedHttp = UserData<HttpState>;

pub(crate) fn state(egress: Egress, timeout: Duration) -> SharedHttp {
    UserData::new(HttpState {
        egress,
        deadline: Instant::now() + timeout,
        status: 0,
        entries: Vec::new(),
    })
}

/// Destino de uma URL. Os dois leitores têm de concordar: o que confere e o que envia.
fn destination(raw: &str) -> Option<(String, Option<i32>)> {
    let parsed = url::Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let sent: ureq::http::Uri = raw.parse().ok()?;
    if !sent.host()?.eq_ignore_ascii_case(&host) {
        return None;
    }
    Some((host, parsed.port_or_known_default().map(i32::from)))
}

#[derive(Deserialize)]
struct Request {
    url: String,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: std::collections::BTreeMap<String, String>,
}

fn refuse(host: &str) -> extism::Error {
    extism::Error::msg(format!("HTTP request to {host} is not allowed"))
}

/// Envia, seguindo redirecionamentos só entre hosts liberados.
fn perform(state: &mut HttpState, request: Request, body: Vec<u8>) -> Result<Vec<u8>, extism::Error> {
    let mut url = request.url;
    let mut method = request.method.unwrap_or_else(|| "GET".to_string()).to_ascii_uppercase();
    let mut headers = request.headers;
    let mut body = body;

    for _ in 0..=MAX_REDIRECTS {
        if state.entries.len() >= MAX_REQUESTS_PER_RUN {
            return Err(extism::Error::msg("too many HTTP requests in one run"));
        }
        let Some((host, port)) = destination(&url) else {
            return Err(extism::Error::msg("invalid or unsupported URL"));
        };
        let request_bytes = (url.len()
            + body.len()
            + headers.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>()) as i64;
        let mut entry = Entry {
            method: method.chars().take(10).collect(),
            host: host.chars().take(255).collect(),
            port,
            request_bytes,
            response_bytes: 0,
            status: None,
            outcome: "blocked",
        };
        // `Host` diferente do destino levaria os dados a outro site no mesmo servidor.
        let other_host_header = headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("host") && hostname(v) != host);
        if !state.egress.allows(&host) || other_host_header {
            entry.request_bytes = 0;
            state.entries.push(entry);
            return Err(refuse(&host));
        }

        let remaining = state.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(extism::Error::msg("timeout"));
        }
        let mut builder = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
        for (k, v) in &headers {
            builder = builder.header(k, v);
        }
        let agent = ureq::agent();
        let sent = if body.is_empty() {
            let request = agent
                .configure_request(builder.body(())?)
                .http_status_as_error(false)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_global(Some(remaining))
                .build();
            ureq::run(request)
        } else {
            let request = agent
                .configure_request(builder.body(body.as_slice())?)
                .http_status_as_error(false)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_global(Some(remaining))
                .build();
            ureq::run(request)
        };
        let response = match sent {
            Ok(response) => response,
            Err(err) => {
                entry.outcome = "failed";
                state.entries.push(entry);
                return Err(extism::Error::msg(format!("HTTP request to {host} failed: {err}")));
            }
        };
        let status = response.status().as_u16();
        entry.status = Some(i32::from(status));
        entry.outcome = "sent";

        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| url::Url::parse(&url).ok()?.join(v).ok());
        // 307 e 308 repetem método e corpo; com corpo, o plugin recebe a resposta e decide.
        let follow = match status {
            301..=303 => true,
            307 | 308 => body.is_empty(),
            _ => false,
        };
        if let Some(next) = location.filter(|_| follow) {
            state.entries.push(entry);
            if next.host_str() != Some(host.as_str()) {
                headers.retain(|k, _| {
                    !["authorization", "cookie", "host"].iter().any(|s| k.eq_ignore_ascii_case(s))
                });
            }
            if status <= 303 && method != "HEAD" {
                method = "GET".to_string();
                body.clear();
            }
            url = next.to_string();
            continue;
        }

        let mut buf = Vec::new();
        let read = response
            .into_body()
            .into_reader()
            .take(MAX_RESPONSE_BYTES + 1)
            .read_to_end(&mut buf);
        entry.response_bytes = buf.len() as i64;
        state.entries.push(entry);
        read?;
        if buf.len() as u64 > MAX_RESPONSE_BYTES {
            return Err(extism::Error::msg("HTTP response is too large"));
        }
        state.status = status;
        return Ok(buf);
    }
    Err(extism::Error::msg("too many redirects"))
}

fn read_block(plugin: &mut CurrentPlugin, offset: &Val) -> Result<Vec<u8>, extism::Error> {
    let offset = offset.unwrap_i64() as u64;
    if offset == 0 {
        return Ok(Vec::new());
    }
    let handle = plugin
        .memory_handle(offset)
        .ok_or_else(|| extism::Error::msg("invalid memory pointer"))?;
    let bytes = plugin.memory_bytes(handle)?.to_vec();
    plugin.memory_free(handle)?;
    Ok(bytes)
}

/// Substituem `http_request` e `http_status_code` do sandbox.
pub(crate) fn host_functions(data: &SharedHttp) -> Vec<Function> {
    let request = Function::new(
        "http_request",
        [ValType::I64, ValType::I64],
        [ValType::I64],
        data.clone(),
        |plugin, inputs, outputs, data| {
            let request: Request = serde_json::from_slice(&read_block(plugin, &inputs[0])?)?;
            let body = read_block(plugin, &inputs[1])?;
            let response = {
                let state = data.get()?;
                let mut state = state.lock().map_err(|_| extism::Error::msg("http state poisoned"))?;
                state.status = 0;
                perform(&mut state, request, body)?
            };
            let out = plugin.memory_new(response)?;
            outputs[0] = plugin.memory_to_val(out);
            Ok(())
        },
    )
    .with_namespace(ENV_NAMESPACE);
    let status = Function::new(
        "http_status_code",
        [],
        [ValType::I32],
        data.clone(),
        |_, _, outputs, data| {
            let state = data.get()?;
            let state = state.lock().map_err(|_| extism::Error::msg("http state poisoned"))?;
            outputs[0] = Val::I32(i32::from(state.status));
            Ok(())
        },
    )
    .with_namespace(ENV_NAMESPACE);
    vec![request, status]
}

/// Grava o que a execução enviou ou tentou enviar. Uma falha aqui não derruba a chamada.
pub(crate) async fn flush(data: &SharedHttp, function: &str) {
    let Some((egress, entries)) = data.get().ok().and_then(|state| {
        let mut state = state.lock().ok()?;
        Some((state.egress.clone(), std::mem::take(&mut state.entries)))
    }) else {
        return;
    };
    if entries.is_empty() {
        return;
    }
    if let Err(err) = store(&egress, function, entries).await {
        tracing::warn!(plugin = %egress.slug, error = %err, "could not record plugin outbound requests");
    }
}

async fn store(egress: &Egress, function: &str, entries: Vec<Entry>) -> Result<()> {
    let rows: Vec<Value> = entries
        .into_iter()
        .map(|e| {
            json!({
                "method": e.method, "host": e.host, "port": e.port,
                "request_bytes": e.request_bytes, "response_bytes": e.response_bytes,
                "status": e.status, "outcome": e.outcome,
            })
        })
        .collect();
    egress
        .db
        .execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            r#"INSERT INTO plugin_outbound_log
                   (plugin_slug, function, method, host, port, request_bytes, response_bytes, status, outcome)
               SELECT $1, $2, r.method, r.host, r.port, r.request_bytes, r.response_bytes, r.status, r.outcome
               FROM jsonb_to_recordset($3) AS r(method text, host text, port int,
                   request_bytes bigint, response_bytes bigint, status int, outcome text)"#,
            vec![egress.slug.clone().into(), function.into(), Value::Array(rows).into()],
        ))
        .await?;
    egress
        .db
        .execute_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM plugin_outbound_log WHERE created_at < now() - make_interval(days => $1)",
            vec![RETENTION_DAYS.into()],
        ))
        .await?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct OutboundReport {
    pub retention_days: i32,
    /// Totais por destino, o mais recente primeiro.
    pub destinations: Vec<Value>,
    /// As 50 últimas requisições.
    pub recent: Vec<Value>,
}

async fn json_rows(db: &DatabaseConnection, sql: &str, slug: &str) -> Result<Vec<Value>> {
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            format!("SELECT to_jsonb(t) AS row FROM ({sql}) t"),
            vec![slug.into()],
        ))
        .await?;
    rows.iter()
        .map(|r| r.try_get::<Value>("", "row").map_err(Error::from))
        .collect()
}

pub async fn report(db: &DatabaseConnection, slug: &str) -> Result<OutboundReport> {
    let destinations = json_rows(
        db,
        "SELECT host, COUNT(*) AS requests,
                COUNT(*) FILTER (WHERE outcome = 'blocked') AS blocked,
                COUNT(*) FILTER (WHERE outcome = 'failed') AS failed,
                SUM(request_bytes)::bigint AS request_bytes,
                SUM(response_bytes)::bigint AS response_bytes,
                MAX(created_at) AS last_at
         FROM plugin_outbound_log WHERE plugin_slug = $1
         GROUP BY host ORDER BY MAX(created_at) DESC LIMIT 100",
        slug,
    )
    .await?;
    let recent = json_rows(
        db,
        "SELECT created_at, function, method, host, port, request_bytes, response_bytes, status, outcome
         FROM plugin_outbound_log WHERE plugin_slug = $1 ORDER BY id DESC LIMIT 50",
        slug,
    )
    .await?;
    Ok(OutboundReport { retention_days: RETENTION_DAYS, destinations, recent })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn egress(hosts: &[&str], exact: bool) -> Egress {
        let db = DatabaseConnection::default();
        Egress::new(db, "x", hosts.iter().map(|h| h.to_string()).collect(), exact)
    }

    #[test]
    fn wildcards_work_only_without_store_data() {
        assert!(egress(&["*.example.com"], false).allows("a.example.com"));
        assert!(!egress(&["*.example.com"], true).allows("a.example.com"));
        assert!(egress(&["Api.Example.com:443"], true).allows("api.example.com"));
        assert!(!egress(&["api.example.com"], true).allows("evil.example.com"));
        assert!(!egress(&["*"], false).allows("169.254.169.254"));
        assert!(!egress(&[], false).allows("api.example.com"));
    }

    #[test]
    fn the_destination_must_read_the_same_for_both_parsers() {
        assert_eq!(destination("https://API.example.com/x?k=1"), Some(("api.example.com".into(), Some(443))));
        assert_eq!(destination("http://ok.com@evil.com/").map(|d| d.0), Some("evil.com".into()));
        for bad in ["ftp://api.example.com/", "https://evil.com\\@ok.com/", "not a url"] {
            let found = destination(bad);
            assert!(found.is_none(), "{bad}: {found:?}");
        }
    }

    #[test]
    fn approval_keeps_only_listed_hosts() {
        let kept = keep_only(vec!["a.com".into(), "b.com:8080".into()], &["B.com".into()]);
        assert_eq!(kept, vec!["b.com:8080".to_string()]);
    }
}
