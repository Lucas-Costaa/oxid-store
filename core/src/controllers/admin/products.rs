use axum::extract::{Multipart, Path, Query};
use loco_rs::prelude::*;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    controllers::upload,
    services::{
        auth::AuthAdmin,
        license_keys,
        media_import::MAX_IMAGE_BYTES,
        product_files,
        catalog::{
            self, CreateProductInput, CreateVariantInput, ListProductsFilter, UpdateProductInput,
            UpdateVariantInput,
        },
    },
};

pub(crate) async fn list(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Query(filter): Query<ListProductsFilter>,
) -> Result<Response> {
    let result = catalog::list_products(&ctx, false, filter).await?;
    format::json(result)
}

pub(crate) async fn create(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Json(input): Json<CreateProductInput>,
) -> Result<Response> {
    let product = catalog::create_product(&ctx, input, &admin.audit_actor()).await?;
    format::json(product)
}

pub(crate) async fn get_one(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    let product = catalog::get_product_by_id(&ctx, id).await?;
    format::json(product)
}

pub(crate) async fn preview_link(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    let path = catalog::preview_path(&ctx, id).await?;
    format::json(serde_json::json!({ "path": path, "expires_in": 3600 }))
}

pub(crate) async fn update(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<UpdateProductInput>,
) -> Result<Response> {
    let product = catalog::update_product(&ctx, id, input, &admin.audit_actor()).await?;
    format::json(product)
}

pub(crate) async fn remove(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    catalog::delete_product(&ctx, id, &admin.audit_actor()).await?;
    format::empty()
}

pub(crate) async fn create_variant(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateVariantInput>,
) -> Result<Response> {
    let variant = catalog::create_variant(&ctx, id, input, &admin.audit_actor()).await?;
    format::json(variant)
}

pub(crate) async fn update_variant(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, variant_id)): Path<(Uuid, Uuid)>,
    Json(input): Json<UpdateVariantInput>,
) -> Result<Response> {
    let variant =
        catalog::update_variant(&ctx, id, variant_id, input, &admin.audit_actor()).await?;
    format::json(variant)
}

pub(crate) async fn delete_variant(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, variant_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    catalog::delete_variant(&ctx, id, variant_id, &admin.audit_actor()).await?;
    format::empty()
}

pub(crate) async fn list_files(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    format::json(product_files::list(&ctx, id).await?)
}

/// Receives one file for a digital product, straight to disk and in pieces.
pub(crate) async fn upload_file(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    mut multipart: Multipart,
) -> Result<Response> {
    let max_bytes = product_files::max_bytes() as usize;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(upload::read_error(max_bytes))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let name = field.file_name().unwrap_or("file").to_string();
        let content_type = field.content_type().map(ToString::to_string);
        let mut upload = product_files::TempUpload::create(&ctx).await?;
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(upload::read_error(max_bytes))?
        {
            upload.write(&chunk).await?;
        }
        let saved = product_files::attach(
            &ctx,
            id,
            upload,
            &name,
            content_type.as_deref(),
            &admin.audit_actor(),
        )
        .await?;
        return format::json(saved);
    }
    Err(Error::BadRequest("multipart field 'file' is required".to_string()))
}

pub(crate) async fn delete_file(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, file_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    product_files::delete(&ctx, id, file_id, &admin.audit_actor()).await?;
    format::empty()
}

pub(crate) async fn license_keys_summary(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    format::json(license_keys::get_summary(&ctx, id).await?)
}

pub(crate) async fn add_license_keys(
    admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<license_keys::AddKeysInput>,
) -> Result<Response> {
    format::json(license_keys::add_keys(&ctx, id, input, &admin.audit_actor()).await?)
}

pub(crate) async fn upload_image(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    mut multipart: Multipart,
) -> Result<Response> {
    let mut file_name: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut position: i32 = 0;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload::read_error(MAX_IMAGE_BYTES))?
    {
        match field.name() {
            Some("position") => {
                if let Ok(text) = field.text().await {
                    if let Ok(parsed) = text.trim().parse::<i32>() {
                        position = parsed;
                    }
                }
            }
            Some("file") => {
                file_name = field.file_name().map(ToString::to_string);
                let data = upload::file_bytes(field, MAX_IMAGE_BYTES).await?;
                file_bytes = Some(data.to_vec());
            }
            _ => {}
        }
    }

    let original_name =
        file_name.ok_or_else(|| Error::BadRequest("multipart field 'file' is required".to_string()))?;
    let bytes =
        file_bytes.ok_or_else(|| Error::BadRequest("multipart field 'file' is required".to_string()))?;

    let image = catalog::save_product_image(&ctx, id, &original_name, bytes, position).await?;
    format::json(image)
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(crate) struct AttachMediaInput {
    media_id: Uuid,
    position: Option<i32>,
}

pub(crate) async fn attach_image(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<AttachMediaInput>,
) -> Result<Response> {
    let image =
        catalog::attach_media_to_product(&ctx, id, input.media_id, input.position.unwrap_or(0))
            .await?;
    format::json(image)
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(crate) struct ReorderImagesInput {
    image_ids: Vec<Uuid>,
}

pub(crate) async fn reorder_images(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<ReorderImagesInput>,
) -> Result<Response> {
    let images = catalog::reorder_product_images(&ctx, id, input.image_ids).await?;
    format::json(images)
}

pub(crate) async fn delete_image(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path((id, image_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    catalog::delete_product_image(&ctx, id, image_id).await?;
    format::empty()
}
