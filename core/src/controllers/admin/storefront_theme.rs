use std::{
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
};

use axum::extract::{Multipart, Path as UrlPath};
use chrono::{DateTime, Utc};
use loco_rs::prelude::*;
use serde::Serialize;
use serde_json::{json, Value};
use zip::ZipArchive;

use crate::{
    controllers::{storefront::spa::storefront_dir, upload},
    services::{
        audit::{self, AuditActor},
        auth::{AuthAdmin, AuthAdminOnly},
        themes::{self, ThemeManifest, HISTORY_DIR},
        versioning,
    },
};

pub(crate) const MAX_ZIP_BYTES: usize = 50 * 1024 * 1024; // 50 MB compressed
const MAX_EXTRACTED_BYTES: u64 = 100 * 1024 * 1024; // 100 MB uncompressed (ZIP bomb protection)
const MAX_SINGLE_FILE_BYTES: u64 = 25 * 1024 * 1024; // 25 MB per file
const MAX_FILES: usize = 2000;

#[derive(Serialize)]
pub struct StorefrontThemeStatus {
    pub mode: String, // "custom" | "default"
    pub path: String,
    pub files_count: usize,
    pub total_bytes: u64,
    pub updated_at: Option<DateTime<Utc>>,
    /// Ausente no tema padrão e em temas enviados antes de existir `theme.json`.
    pub theme: Option<ThemeManifest>,
    /// Preenchido na resposta de upload ou rollback.
    pub previous_version: Option<String>,
    pub change: Option<String>,
}

fn dir_stats(root: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if entry.file_name() == HISTORY_DIR {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(meta) = entry.metadata() {
                count += 1;
                bytes += meta.len();
            }
        }
    }
    (count, bytes)
}

fn current_status() -> StorefrontThemeStatus {
    let dir = storefront_dir();
    let index = dir.join("index.html");
    if index.is_file() {
        let (files_count, total_bytes) = dir_stats(&dir);
        let updated_at = fs::metadata(&index)
            .ok()
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from);
        StorefrontThemeStatus {
            mode: "custom".to_string(),
            path: dir.to_string_lossy().to_string(),
            files_count,
            total_bytes,
            updated_at,
            theme: themes::read_manifest(&dir),
            previous_version: None,
            change: None,
        }
    } else {
        StorefrontThemeStatus {
            mode: "default".to_string(),
            path: dir.to_string_lossy().to_string(),
            files_count: 0,
            total_bytes: 0,
            updated_at: None,
            theme: None,
            previous_version: None,
            change: None,
        }
    }
}

fn safe_zip_relpath(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(p) => {
                let s = p.to_string_lossy();
                if s == "__MACOSX" || s == ".DS_Store" || s == HISTORY_DIR {
                    return None;
                }
                out.push(p);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn extract_theme_zip(zip_bytes: Vec<u8>, target_dir: &Path) -> std::result::Result<(), String> {
    if zip_bytes.is_empty() {
        return Err("uploaded ZIP file is empty".to_string());
    }
    if zip_bytes.len() > MAX_ZIP_BYTES {
        return Err("ZIP exceeds 50 MB limit".to_string());
    }

    let cursor = Cursor::new(zip_bytes.as_slice());
    let mut archive = ZipArchive::new(cursor).map_err(|e| format!("invalid ZIP archive: {e}"))?;

    // Collect valid file entries first so we can detect a single top-level wrapper folder (e.g. dist/)
    let mut entries: Vec<(usize, PathBuf)> = Vec::new();
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|e| format!("failed reading ZIP entry: {e}"))?;
        if file.is_dir() {
            continue;
        }
        if let Some(rel) = safe_zip_relpath(file.name()) {
            entries.push((i, rel));
        }
    }

    if entries.is_empty() {
        return Err("ZIP archive contains no valid files".to_string());
    }
    if entries.len() > MAX_FILES {
        return Err(format!("ZIP archive exceeds maximum of {MAX_FILES} files"));
    }

    // If there is no root index.html, check if all files sit inside one top-level folder (like dist/)
    let has_root_index = entries
        .iter()
        .any(|(_, p)| p == Path::new("index.html"));

    let strip_prefix: Option<PathBuf> = if !has_root_index {
        let first_top = entries[0].1.components().next().map(|c| PathBuf::from(c.as_os_str()));
        if let Some(top) = first_top {
            let all_under_top = entries.iter().all(|(_, p)| p.starts_with(&top));
            let has_nested_index = entries
                .iter()
                .any(|(_, p)| p.strip_prefix(&top).ok() == Some(Path::new("index.html")));
            if all_under_top && has_nested_index {
                Some(top)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    if !has_root_index && strip_prefix.is_none() {
        return Err(
            "ZIP must contain an index.html at its root (or inside a single top-level folder like dist/)"
                .to_string(),
        );
    }

    // Extract into a fresh staging directory first
    let parent = target_dir.parent().unwrap_or_else(|| Path::new("/tmp"));
    fs::create_dir_all(parent).map_err(|e| format!("failed creating parent dir: {e}"))?;
    let staging = parent.join(format!(".storefront_staging_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&staging).map_err(|e| format!("failed creating staging dir: {e}"))?;

    let mut total_extracted: u64 = 0;

    for (idx, rel) in entries {
        let final_rel = match &strip_prefix {
            Some(prefix) => rel.strip_prefix(prefix).unwrap_or(&rel).to_path_buf(),
            None => rel,
        };
        if final_rel.as_os_str().is_empty() {
            continue;
        }
        let dest = staging.join(&final_rel);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p).map_err(|e| format!("failed creating directory: {e}"))?;
        }
        let entry = archive
            .by_index(idx)
            .map_err(|e| format!("failed reading entry: {e}"))?;
        let mut buf = Vec::new();
        entry
            .take(MAX_SINGLE_FILE_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("failed extracting file: {e}"))?;
        if (buf.len() as u64) > MAX_SINGLE_FILE_BYTES {
            let _ = fs::remove_dir_all(&staging);
            return Err("a file inside the ZIP exceeds the 25 MB limit".to_string());
        }
        total_extracted = total_extracted.saturating_add(buf.len() as u64);
        if total_extracted > MAX_EXTRACTED_BYTES {
            let _ = fs::remove_dir_all(&staging);
            return Err("extracted storefront exceeds the 100 MB limit (ZIP bomb protection)".to_string());
        }
        fs::write(&dest, buf).map_err(|e| format!("failed writing file: {e}"))?;
    }

    if let Err(message) = register_version(&staging, target_dir, &zip_bytes) {
        let _ = fs::remove_dir_all(&staging);
        return Err(message);
    }

    // Replace target_dir cleanly (works even if target_dir is a Docker volume mount point)
    fs::create_dir_all(target_dir).map_err(|e| format!("failed preparing storefront dir: {e}"))?;
    if let Ok(existing) = fs::read_dir(target_dir) {
        for item in existing.flatten() {
            if item.file_name() == HISTORY_DIR {
                continue;
            }
            let p = item.path();
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }

    fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let to = dst.join(entry.file_name());
            if ty.is_dir() {
                copy_dir_recursive(&entry.path(), &to)?;
            } else {
                fs::copy(entry.path(), to)?;
            }
        }
        Ok(())
    }

    let copy_res = copy_dir_recursive(&staging, target_dir);
    let _ = fs::remove_dir_all(&staging);
    copy_res.map_err(|e| format!("failed installing storefront files: {e}"))?;
    themes::prune(target_dir);

    Ok(())
}

fn staged_files(root: &Path) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let name = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().into_owned();
                out.push((name, fs::read(&path)?));
            }
        }
    }
    Ok(out)
}

/// Exige um `theme.json` válido e compatível, e guarda a versão para rollback.
fn register_version(staging: &Path, root: &Path, zip: &[u8]) -> std::result::Result<(), String> {
    let raw = fs::read(staging.join(themes::THEME_FILE))
        .map_err(|_| "theme.json is required next to index.html (slug, name, version)".to_string())?;
    let manifest = themes::parse_manifest(&raw)?;
    if let Some(reason) = versioning::incompatibility(manifest.min_oxidstore_version.as_deref()) {
        return Err(reason);
    }
    let files = staged_files(staging).map_err(|e| format!("failed reading theme files: {e}"))?;
    let hash = themes::hash_files(files.iter().map(|(n, d)| (n.as_str(), d.as_slice())));
    themes::remember(root, &manifest, &hash, zip)
}

async fn install(
    ctx: &AppContext,
    actor: &AuditActor,
    action: &str,
    bytes: Vec<u8>,
) -> Result<Response> {
    let target = storefront_dir();
    let before = themes::read_manifest(&target);
    let before_mode = if target.join("index.html").is_file() {
        "custom"
    } else {
        "default"
    };

    tokio::task::spawn_blocking(move || extract_theme_zip(bytes, &target))
        .await
        .map_err(|e| Error::Message(format!("task join error: {e}")))?
        .map_err(Error::BadRequest)?;

    let mut status = current_status();
    if let Some(now) = &status.theme {
        let same_theme = before.as_ref().filter(|b| b.slug == now.slug);
        status.change = Some(
            versioning::change(same_theme.map(|b| b.version.as_str()), &now.version, None).to_string(),
        );
        status.previous_version = same_theme.map(|b| b.version.clone());
    }

    let entity_id = status
        .theme
        .as_ref()
        .map(|t| t.slug.clone())
        .unwrap_or_else(|| "custom".to_string());
    let before_snap = json!({
        "mode": before_mode,
        "slug": before.as_ref().map(|t| &t.slug),
        "name": before.as_ref().map(|t| &t.name),
        "version": before.as_ref().map(|t| &t.version),
    });
    let after_snap = json!({
        "mode": status.mode,
        "slug": status.theme.as_ref().map(|t| &t.slug),
        "name": status.theme.as_ref().map(|t| &t.name),
        "version": status.theme.as_ref().map(|t| &t.version),
    });
    let diff = audit::diff_objects(&before_snap, &after_snap);
    audit::record(&ctx.db, actor, action, "theme", entity_id, diff).await?;

    format::json(status)
}

pub(crate) async fn list_versions(_admin: AuthAdmin) -> Result<Response> {
    format::json(themes::list(&storefront_dir()))
}

pub(crate) async fn activate_version(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    UrlPath((slug, version)): UrlPath<(String, String)>,
) -> Result<Response> {
    let bytes = themes::stored_zip(&storefront_dir(), &slug, &version).ok_or_else(|| Error::NotFound)?;
    install(&ctx, &admin.audit_actor(), "theme.rollback", bytes).await
}

pub(crate) async fn get_theme(_admin: AuthAdmin) -> Result<Response> {
    format::json(current_status())
}

pub(crate) async fn upload_theme(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    mut multipart: Multipart,
) -> Result<Response> {
    let mut zip_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload::read_error(MAX_ZIP_BYTES))?
    {
        if field.name() == Some("file") || zip_bytes.is_none() {
            let data = upload::file_bytes(field, MAX_ZIP_BYTES).await?;
            if !data.is_empty() {
                zip_bytes = Some(data.to_vec());
                break;
            }
        }
    }

    let bytes = zip_bytes.ok_or_else(|| Error::BadRequest("missing 'file' field".to_string()))?;
    install(&ctx, &admin.audit_actor(), "theme.upload", bytes).await
}

pub(crate) async fn reset_theme(admin: AuthAdminOnly, State(ctx): State<AppContext>) -> Result<Response> {
    let target = storefront_dir();
    let before = themes::read_manifest(&target);
    let was_custom = target.join("index.html").is_file();

    if target.exists() {
        if let Ok(entries) = fs::read_dir(&target) {
            for entry in entries.flatten() {
                if entry.file_name() == HISTORY_DIR {
                    continue;
                }
                let p = entry.path();
                if p.is_dir() {
                    let _ = fs::remove_dir_all(p);
                } else {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }

    let status = current_status();
    if was_custom {
        let entity_id = before
            .as_ref()
            .map(|t| t.slug.clone())
            .unwrap_or_else(|| "default".to_string());
        audit::record(
            &ctx.db,
            &admin.audit_actor(),
            "theme.reset",
            "theme",
            entity_id,
            json!({
                "mode": { "before": "custom", "after": "default" },
                "version": { "before": before.as_ref().map(|t| &t.version), "after": Value::Null },
            }),
        )
        .await?;
    }

    format::json(status)
}
