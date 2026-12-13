use axum::extract::{Multipart, Path, Query};
use loco_rs::prelude::*;
use uuid::Uuid;

use crate::{
    controllers::upload,
    services::{
        auth::AuthUser,
        reviews::{self, CreateReviewInput, PublicReviewsQuery, UpdateReviewInput, MAX_IMAGE_BYTES},
    },
};

pub(crate) async fn list(
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Query(query): Query<PublicReviewsQuery>,
) -> Result<Response> {
    format::json(reviews::list_public(&ctx, &slug, query).await?)
}

pub(crate) async fn eligibility(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
) -> Result<Response> {
    format::json(reviews::eligibility(&ctx, auth.user.id, &slug).await?)
}

pub(crate) async fn create(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(slug): Path<String>,
    Json(input): Json<CreateReviewInput>,
) -> Result<Response> {
    format::json(reviews::create(&ctx, auth.user.id, &slug, input).await?)
}

pub(crate) async fn update(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<UpdateReviewInput>,
) -> Result<Response> {
    format::json(reviews::update_own(&ctx, auth.user.id, id, input).await?)
}

pub(crate) async fn remove(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    reviews::delete_own(&ctx, auth.user.id, id).await?;
    format::empty()
}

pub(crate) async fn upload_image(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    mut multipart: Multipart,
) -> Result<Response> {
    let mut bytes: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload::read_error(MAX_IMAGE_BYTES))?
    {
        if field.name() == Some("file") {
            let data = upload::file_bytes(field, MAX_IMAGE_BYTES).await?;
            bytes = Some(data.to_vec());
        }
    }
    let bytes =
        bytes.ok_or_else(|| Error::BadRequest("multipart field 'file' is required".to_string()))?;
    format::json(reviews::add_image(&ctx, auth.user.id, id, bytes).await?)
}

pub(crate) async fn remove_image(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path((id, image_id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    format::json(reviews::delete_image(&ctx, auth.user.id, id, image_id).await?)
}
