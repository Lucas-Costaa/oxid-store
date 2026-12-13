use axum::extract::Path;
use loco_rs::prelude::*;
use uuid::Uuid;

use crate::services::{
    account::{self, AddressInput, ChangePasswordInput, UpdateProfileInput},
    auth::AuthUser,
    marketing::{self, MarketingOptInInput},
    social_login,
};

pub(crate) async fn update_profile(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Json(input): Json<UpdateProfileInput>,
) -> Result<Response> {
    format::json(account::update_profile(&ctx, auth.user, input).await?)
}

pub(crate) async fn change_password(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Json(input): Json<ChangePasswordInput>,
) -> Result<Response> {
    format::json(account::change_password(&ctx, auth.user, input).await?)
}

pub(crate) async fn list_addresses(auth: AuthUser, State(ctx): State<AppContext>) -> Result<Response> {
    format::json(account::list_addresses(&ctx, auth.user.id).await?)
}

pub(crate) async fn create_address(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Json(input): Json<AddressInput>,
) -> Result<Response> {
    format::json(account::create_address(&ctx, auth.user.id, input).await?)
}

pub(crate) async fn update_address(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<AddressInput>,
) -> Result<Response> {
    format::json(account::update_address(&ctx, auth.user.id, id, input).await?)
}

pub(crate) async fn set_default_address(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    format::json(account::set_default_address(&ctx, auth.user.id, id).await?)
}

pub(crate) async fn delete_address(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    account::delete_address(&ctx, auth.user.id, id).await?;
    format::empty()
}

pub(crate) async fn marketing_opt_in(auth: AuthUser, State(ctx): State<AppContext>) -> Result<Response> {
    // A box ticked in a guest checkout shows up once the e-mail is proven.
    social_login::link_guest_orders(&ctx.db, auth.user.id).await?;
    format::json(marketing::status(&ctx.db, auth.user.id).await?)
}

pub(crate) async fn set_marketing_opt_in(
    auth: AuthUser,
    State(ctx): State<AppContext>,
    Json(input): Json<MarketingOptInInput>,
) -> Result<Response> {
    social_login::link_guest_orders(&ctx.db, auth.user.id).await?;
    marketing::record(&ctx.db, auth.user.id, input.opted_in, marketing::Origin::Account, None).await?;
    format::json(marketing::status(&ctx.db, auth.user.id).await?)
}
