//! `/api/me`: one's own account.

use axum::Json;
use zettel_api::{Me, UpdateProfile};

use crate::ApiError;
use crate::app_error::AppError;
use crate::auth::CurrentSession;
use crate::http::Body;
use crate::stub::not_built;

/// Changes the name other people see.
#[utoipa::path(
    patch,
    path = "/api/me",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    request_body = UpdateProfile,
    responses(
        (status = 200, description = "The changed account", body = Me),
        (status = 400, response = ApiError),
        (status = 401, response = ApiError),
        (status = 403, response = ApiError),
        (status = 404, response = ApiError),
        (status = 429, response = ApiError),
        (status = 500, response = ApiError),
        (status = 503, response = ApiError),
    )
)]
pub(crate) async fn update_profile(
    CurrentSession(_session): CurrentSession,
    Body(_change): Body<UpdateProfile>,
) -> Result<Json<Me>, AppError> {
    Err(not_built())
}
