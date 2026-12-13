use axum::extract::{Multipart, Path, Query};
use loco_rs::prelude::*;
use uuid::Uuid;

use crate::{
    controllers::upload,
    services::{
        auth::AuthAdmin,
        media::{self, ListMediaFilter},
        media_import::MAX_IMAGE_BYTES,
    },
};

pub(crate) async fn list(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Query(filter): Query<ListMediaFilter>,
) -> Result<Response> {
    let result = media::list_media(&ctx, filter).await?;
    format::json(result)
}

pub(crate) async fn upload(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    mut multipart: Multipart,
) -> Result<Response> {
    let mut file_name: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut alt_text: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload::read_error(MAX_IMAGE_BYTES))?
    {
        match field.name() {
            Some("alt_text") => {
                if let Ok(text) = field.text().await {
                    let trimmed = text.trim().to_string();
                    if !trimmed.is_empty() {
                        alt_text = Some(trimmed);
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

    let asset = media::upload_media(&ctx, "gallery", &original_name, bytes, alt_text).await?;
    format::json(asset)
}

pub(crate) async fn remove(
    _admin: AuthAdmin,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    media::delete_media(&ctx, id).await?;
    format::empty()
}
