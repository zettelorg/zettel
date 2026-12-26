//! What the sign-in page offers.

use axum::Json;
use axum::extract::State;
use zettel_api::{NewAccounts, SignInMethods, SsoProvider};

use super::{AutoRedirect, key};
use crate::AppState;
use crate::app_error::AppError;
use crate::error::PublicRefusals;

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
pub(crate) async fn list_sign_in_methods(
    State(state): State<AppState>,
) -> Result<Json<SignInMethods>, AppError> {
    let password = state.config().password_sign_in;
    let Some(sso) = state.sso() else {
        return Ok(Json(SignInMethods {
            password,
            new_accounts: NewAccounts::Invited,
            providers: Vec::new(),
            redirect_to: None,
        }));
    };
    let (config, key) = (sso.config(), key()?);
    Ok(Json(SignInMethods {
        password,
        new_accounts: config.new_accounts,
        redirect_to: match config.auto_redirect {
            AutoRedirect::On => Some(key.clone()),
            AutoRedirect::Off => None,
        },
        providers: vec![SsoProvider {
            key,
            name: config.name.clone(),
            sign_out_url: sso.client().sign_out_url().map(Into::into),
        }],
    }))
}
