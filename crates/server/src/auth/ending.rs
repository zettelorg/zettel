//! What a connection that outlives its request has to know of the credential it was opened with.

use zettel_api::{ApiTokenId, SessionId};
use zettel_db::{AccountSignal, Credential, Principal};

/// Why a credential is of no use any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CredentialEnd {
    /// The password was changed in this session, which has another id and another cookie now. Whoever may
    /// have that one connects again. They are not signed out: the browser may not have its new cookie yet.
    Renewed,
    /// The session or token has ended, or the account is disabled.
    Over,
}

/// The session of the caller. `None` for a program.
pub(crate) fn session_of(caller: &Principal) -> Option<SessionId> {
    match caller.credential() {
        Credential::Session { id, .. } | Credential::Assistant { session: id } => Some(*id),
        Credential::Token { .. } => None,
    }
}

pub(crate) fn has_token(caller: &Principal, token: ApiTokenId) -> bool {
    match caller.credential() {
        Credential::Session { .. } | Credential::Assistant { .. } => false,
        Credential::Token { id, .. } => *id == token,
    }
}

/// Whether this signal ends the credential of the caller.
pub(crate) fn credential_end(caller: &Principal, signal: &AccountSignal) -> Option<CredentialEnd> {
    let session = session_of(caller);
    let is_over = match signal {
        AccountSignal::SessionRenewed { old, .. } => {
            return (session == Some(*old)).then_some(CredentialEnd::Renewed);
        }
        AccountSignal::SessionEnded(id) => session == Some(*id),
        AccountSignal::UserSessionsEnded { user_id, except } => {
            *user_id == caller.user_id() && session.is_some() && session != *except
        }
        AccountSignal::TokenEnded(id) => has_token(caller, *id),
        AccountSignal::UserDisabled(user) => *user == caller.user_id(),
    };
    is_over.then_some(CredentialEnd::Over)
}
