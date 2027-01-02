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
        .routes(routes!(session::get_session))
        .routes(routes!(setup::claim_instance))
        .routes(routes!(login::start_session))
        .routes(routes!(login::end_current_session))
        .routes(routes!(reset::reset_password))
        .routes(routes!(me::change_profile, me::delete_own_account))
        .routes(routes!(me::get_own_deletion))
        .routes(routes!(me::change_password))
        .routes(routes!(me::list_sessions, me::end_other_sessions))
        .routes(routes!(me::end_session))
        .routes(routes!(admin::list_accounts))
        .routes(routes!(admin::change_account, admin::delete_account))
        .routes(routes!(admin::get_account_deletion))
        .routes(routes!(admin::create_reset_link))
        .routes(routes!(admin::list_instance_audit))
}
