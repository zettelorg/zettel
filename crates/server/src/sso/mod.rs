//! Signing in through a provider (OpenID Connect), and connecting accounts to it.
//!
//! The protocol is in `zettel-oidc`, and who gets into which account in `zettel-db`. Here are the
//! routes, the settings, and the rule for whose password still counts.

mod account;
mod admin;
mod app;
mod asking;
mod browser_rules;
mod callback;
mod config;
mod connect;
mod cookie;
mod finish;
mod landing;
mod logout;
mod logouts;
mod methods;
mod person;
pub mod policy;
mod provider;
mod rules;
mod start;
pub(crate) mod tokens;

pub use asking::run_sso_questions;
pub use config::{AutoRedirect, SsoConfig};
pub use provider::SsoProviderState;

#[cfg(test)]
pub(crate) use config::USUAL_SCOPES;
pub(crate) use config::read as read_config;

use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::ProviderKey;

use crate::AppState;
use crate::app_error::AppError;

/// The only provider there is so far, in addresses.
pub(crate) const PROVIDER: &str = "oidc";

/// [`PROVIDER`] in answers.
fn key() -> Result<ProviderKey, AppError> {
    ProviderKey::try_from(PROVIDER.to_owned()).map_err(|error| AppError::Internal(error.into()))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ProviderPath {
    pub(crate) provider: ProviderKey,
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(methods::get_sign_in_methods))
        .routes(routes!(start::start_sso_sign_in))
        .routes(routes!(callback::finish_sso_sign_in))
        .routes(routes!(
            connect::get_pending_connection,
            connect::confirm_connection,
            connect::drop_connection
        ))
        .routes(routes!(app::get_app_sign_in, app::answer_app_sign_in))
        .routes(routes!(app::claim_app_session))
        .routes(routes!(logout::end_provider_sessions))
        .routes(routes!(account::get_sign_in_settings))
        .routes(routes!(account::disconnect_provider))
        .routes(routes!(admin::get_sso_overview))
        .routes(routes!(
            browser_rules::list_sso_rules,
            browser_rules::change_sso_rules
        ))
        .routes(routes!(browser_rules::preview_sso_rules))
}
