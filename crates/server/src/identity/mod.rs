//! Accounts: setting the server up, signing in, and one's own account.

mod me;
mod session;

use axum::Router;
use axum::routing::{get, patch};
use utoipa::OpenApi;

use crate::AppState;

#[derive(Debug, OpenApi)]
#[openapi(paths(session::current_session, me::update_profile))]
pub(crate) struct Doc;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/session", get(session::current_session))
        .route("/me", patch(me::update_profile))
}
