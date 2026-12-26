//! `POST /api/setup`: claiming a new server.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{ClaimInstance, Me};

use crate::app_error::AppError;
use crate::auth::SetCookie;
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Makes the first account, an admin, and its first workspace, and signs in.
///
/// Needs the token from the link that an unclaimed server prints when it
/// starts. `link_invalid`: the token is wrong or was replaced by a restart.
/// `conflict`: the server has been claimed.
#[utoipa::path(
    post,
    path = "/api/setup",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    request_body = ClaimInstance,
    responses(
        (status = 201, description = "The new account", body = Me),
        PublicRefusals,
        (status = 409, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn claim_instance(
    State(_state): State<AppState>,
    Client {
        ip: _ip,
        user_agent: _user_agent,
    }: Client,
    Body(_body): Body<ClaimInstance>,
) -> Result<(StatusCode, SetCookie, Json<Me>), AppError> {
    Err(not_built())
}
