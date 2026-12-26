//! Accounts: setting the server up, signing in, and one's own account.

mod admin;
mod login;
mod me;
mod reset;
mod session;
mod setup;

use axum::Router;
use axum::routing::{delete, get, patch, post, put};
use utoipa::OpenApi;

use crate::AppState;

#[derive(Debug, OpenApi)]
#[openapi(paths(
    session::current_session,
    setup::claim_instance,
    login::login,
    login::logout,
    reset::reset_password,
    me::update_profile,
    me::change_password,
    me::sessions,
    me::end_other_sessions,
    me::end_session,
    admin::users,
    admin::change_user,
    admin::create_reset_link,
    admin::instance_audit,
))]
pub(crate) struct Doc;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/session", get(session::current_session))
        .route("/setup", post(setup::claim_instance))
        .route("/auth/login", post(login::login))
        .route("/auth/logout", post(login::logout))
        .route("/auth/password-reset", post(reset::reset_password))
        .route("/me", patch(me::update_profile))
        .route("/me/password", put(me::change_password))
        .route(
            "/me/sessions",
            get(me::sessions).delete(me::end_other_sessions),
        )
        .route("/me/sessions/{session_id}", delete(me::end_session))
        .route("/admin/users", get(admin::users))
        .route("/admin/users/{user_id}", patch(admin::change_user))
        .route(
            "/admin/users/{user_id}/reset-link",
            post(admin::create_reset_link),
        )
        .route("/admin/audit", get(admin::instance_audit))
}
