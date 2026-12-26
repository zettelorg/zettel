//! Whose password signs them in (`ZETTEL_PASSWORD_SIGN_IN`). The sign-in page shows the same rule,
//! but only this enforces it.

use zettel_api::{ApiErrorCode, PasswordSignIn, UserId};
use zettel_db::{DbError, Refusal};

use crate::AppState;

const PASSWORD_SIGN_IN_OFF: Refusal = Refusal::new(
    ApiErrorCode::PasswordSignInOff,
    "this account signs in through the provider, not with a password",
);

/// Call it for somebody who has just typed the right password, and before they get a session. For a
/// wrong password the answer stays `invalid_credentials`, so that this tells nobody anything about
/// an account that is not theirs.
///
/// # Errors
///
/// `password_sign_in_off` if the account has to use the provider. Otherwise fails if a query fails.
pub async fn password_allowed(state: &AppState, user: UserId) -> Result<(), DbError> {
    let policy = state.config().password_sign_in;
    if state.db().may_use_password(user, policy).await? {
        Ok(())
    } else {
        Err(PASSWORD_SIGN_IN_OFF.into())
    }
}

/// Call it before anything else for somebody new who chooses a password. They are no admin, so under
/// [`PasswordSignIn::Admins`] they could not sign in with it.
///
/// # Errors
///
/// `password_sign_in_off`.
pub fn new_password_account_allowed(state: &AppState) -> Result<(), Refusal> {
    match state.config().password_sign_in {
        PasswordSignIn::Everyone => Ok(()),
        PasswordSignIn::Admins => Err(PASSWORD_SIGN_IN_OFF),
    }
}
