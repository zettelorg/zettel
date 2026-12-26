//! `POST /api/setup`: claiming a new server.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{ClaimInstance, Me};
use zettel_db::{NewAccount, SecretHash, SessionSecret};

use crate::app_error::AppError;
use crate::auth::{SetCookie, random_bytes};
use crate::error::PublicRefusals;
use crate::http::{Body, Client, Named};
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
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("add"))),
    request_body = ClaimInstance,
    responses(
        (status = 201, description = "The new account", body = Me),
        PublicRefusals,
        (status = 409, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn claim_instance(
    State(state): State<AppState>,
    client: Client,
    Named(change): Named,
    Body(claim): Body<ClaimInstance>,
) -> Result<(StatusCode, SetCookie, Json<Me>), AppError> {
    let token = SecretHash::of(&claim.token);
    state.db().check_setup_link(&token).await?;
    let account = NewAccount {
        email: &claim.email,
        display_name: &claim.display_name,
        password_hash: &state.hasher().hash(claim.password).await?,
    };
    let secret = SessionSecret::from_bytes(&random_bytes()?);
    let session = SecretHash::of(&secret);
    let session = client.new_session(&session);
    let me = state
        .db()
        .claim_instance(&token, account, &claim.workspace_name, session, change)
        .await?;
    let cookie = state.session_cookie().set(&secret);
    Ok((StatusCode::CREATED, cookie, Json(me)))
}
