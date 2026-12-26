//! Joining a workspace with an invite.

use crate::{NewAccount, NewSession, SessionPrincipal};

/// Who accepts an invite.
#[derive(Debug, Clone, Copy)]
pub enum Invitee<'a> {
    /// Somebody who is signed in. An API token cannot accept for them.
    Current(&'a SessionPrincipal),
    /// Somebody new, who is signed in with `session` afterwards.
    New {
        account: NewAccount<'a>,
        session: NewSession<'a>,
    },
}
