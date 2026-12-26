//! Accounts: setting the server up, signing in, and one's own account.

mod admin;
mod login;
mod me;
mod reset;
mod session;
mod setup;

pub(crate) use login::check_password;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(session::current_session))
        .routes(routes!(setup::claim_instance))
        .routes(routes!(login::login))
        .routes(routes!(login::logout))
        .routes(routes!(reset::reset_password))
        .routes(routes!(me::update_profile))
        .routes(routes!(me::change_password))
        .routes(routes!(me::sessions, me::end_other_sessions))
        .routes(routes!(me::end_session))
        .routes(routes!(admin::users))
        .routes(routes!(admin::change_user))
        .routes(routes!(admin::create_reset_link))
        .routes(routes!(admin::instance_audit))
}
