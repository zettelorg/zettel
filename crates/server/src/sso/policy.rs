//! Whose password signs them in (`ZETTEL_PASSWORD_SIGN_IN`). The sign-in page shows the same rule, but
//! only the server enforces it: here for new accounts, and in `Db::start_session` for the others.

use zettel_api::PasswordSignIn;
use zettel_db::Refusal;

use crate::AppState;

/// Call it before anything else for somebody new who chooses a password. They are no admin, so under
/// [`PasswordSignIn::Admins`] they could not sign in with it.
///
/// # Errors
///
/// [`Refusal::PASSWORD_SIGN_IN_OFF`].
pub fn new_password_account_allowed(state: &AppState) -> Result<(), Refusal> {
    match state.config().password_sign_in {
        PasswordSignIn::Everyone => Ok(()),
        PasswordSignIn::Admins => Err(Refusal::PASSWORD_SIGN_IN_OFF),
    }
}
