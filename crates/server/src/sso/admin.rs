//! `/api/admin/sso`: how single sign-on is set up, and whether it works.

use axum::Json;
use axum::extract::State;
use zettel_api::SsoOverview;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::AsInstanceAdmin;
use crate::error::Refusals;
use crate::stub::not_built;

/// The settings for single sign-on, and the accounts that are not connected.
///
/// Asks the provider now whether it works, so this can take a while. The settings come from the
/// server's environment and cannot be changed here. The client secret is not among them.
#[utoipa::path(
    get,
    path = "/api/admin/sso",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "Single sign-on", body = SsoOverview),
        Refusals,
    )
)]
pub(crate) async fn overview(
    State(_state): State<AppState>,
    AsInstanceAdmin(_admin): AsInstanceAdmin,
) -> Result<Json<SsoOverview>, AppError> {
    Err(not_built())
}
