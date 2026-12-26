//! What the sign-in page offers.

use axum::Json;
use axum::extract::State;
use zettel_api::SignInMethods;

use crate::AppState;
use crate::app_error::AppError;
use crate::error::PublicRefusals;
use crate::stub::not_built;

/// The ways to sign in to this server.
///
/// Answers at once, also while the provider does not.
#[utoipa::path(
    get,
    path = "/api/auth/methods",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The ways to sign in", body = SignInMethods),
        PublicRefusals,
    )
)]
pub(crate) async fn sign_in_methods(
    State(_state): State<AppState>,
) -> Result<Json<SignInMethods>, AppError> {
    Err(not_built())
}
