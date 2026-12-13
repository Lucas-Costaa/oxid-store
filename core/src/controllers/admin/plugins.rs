use axum::extract::{Multipart, Path};
use loco_rs::prelude::*;
use serde_json::Value;

use crate::{
    controllers::upload,
    plugins::{
        manager::{self, TogglePluginInput},
        outbound, versions,
    },
    services::auth::{AuthAdmin, AuthAdminOnly},
};

pub(crate) async fn list(_admin: AuthAdmin, State(ctx): State<AppContext>) -> Result<Response> {
    let plugins = manager::list_plugins(&ctx).await?;
    format::json(plugins)
}

/// Largest plugin package accepted by the upload routes.
pub(crate) const MAX_PACKAGE_BYTES: usize = 50 * 1024 * 1024;

async fn package_from_multipart(mut multipart: Multipart) -> Result<Vec<u8>> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload::read_error(MAX_PACKAGE_BYTES))?
    {
        if field.name() == Some("file") {
            let data = upload::file_bytes(field, MAX_PACKAGE_BYTES).await?;
            return Ok(data.to_vec());
        }
    }

    Err(Error::BadRequest(
        "multipart field 'file' (.zip or .oxid) is required".to_string(),
    ))
}

pub(crate) async fn inspect(
    _admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    multipart: Multipart,
) -> Result<Response> {
    let bytes = package_from_multipart(multipart).await?;
    format::json(manager::inspect_plugin_package(&ctx, bytes).await?)
}

pub(crate) async fn upload(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    multipart: Multipart,
) -> Result<Response> {
    let bytes = package_from_multipart(multipart).await?;
    format::json(manager::install_plugin_package(&ctx, bytes, &admin.audit_actor()).await?)
}

pub(crate) async fn detail(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
) -> Result<Response> {
    format::json(manager::get_plugin_detail(&ctx, &slug).await?)
}

pub(crate) async fn test(
    _admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Json(input): Json<Value>,
) -> Result<Response> {
    format::json(manager::test_plugin(&ctx, &slug, input).await?)
}

pub(crate) async fn list_versions(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
) -> Result<Response> {
    format::json(versions::list(&ctx, &slug).await?)
}

pub(crate) async fn outbound_report(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
) -> Result<Response> {
    manager::find_plugin(&ctx, &slug).await?;
    format::json(outbound::report(&ctx.db, &slug).await?)
}

/// Query of the activate-version call.
#[derive(Debug, Default, serde::Deserialize, schemars::JsonSchema)]
pub(crate) struct ActivateQuery {
    /// Accept replacing the plugin's current data with the earlier copy when going back to an older data format.
    #[serde(default)]
    pub restore_data: bool,
}

pub(crate) async fn activate_version(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    Path((slug, version)): Path<(String, String)>,
    Query(query): Query<ActivateQuery>,
) -> Result<Response> {
    format::json(
        versions::activate(&ctx, &slug, &version, query.restore_data, &admin.audit_actor()).await?,
    )
}

pub(crate) async fn toggle(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Json(input): Json<TogglePluginInput>,
) -> Result<Response> {
    let updated =
        manager::toggle_plugin(&ctx, &slug, input.is_active, &admin.audit_actor()).await?;
    format::json(updated)
}

pub(crate) async fn update_config(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Json(config): Json<Value>,
) -> Result<Response> {
    let updated =
        manager::update_plugin_config(&ctx, &slug, config, &admin.audit_actor()).await?;
    format::json(updated)
}

pub(crate) async fn remove(
    admin: AuthAdminOnly,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
) -> Result<Response> {
    manager::delete_plugin(&ctx, &slug, &admin.audit_actor()).await?;
    format::empty()
}
