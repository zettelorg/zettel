//! Why a socket ends.

use std::time::Duration;

use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use crate::auth::CredentialEnd;

/// Why the server ends a socket. The client reads it from the close code, and either connects again
/// after a while, or shows somebody that they are out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goodbye {
    /// The client went away, or has not been heard of for too long. Nobody is there to be told.
    Gone,
    /// The server stops.
    ShuttingDown,
    /// The client said something, and it has nothing to say.
    Unexpected,
    /// The database could not say what the caller may see, so nothing can be told any more.
    Failed,
    /// The password was changed in this session, which has another cookie now. Whoever may have it opens
    /// another socket. This is not `SignedOut`: the browser may not have its new cookie yet, and would
    /// hear that nobody is signed in.
    Renewed,
    /// The client reads too slowly, or access changes faster than this socket can follow.
    TooSlow,
    /// The session or the API token has ended, or the account is disabled.
    SignedOut,
    /// The caller is no longer a member of the workspace.
    Removed,
    /// There is no such workspace any more.
    WorkspaceDeleted,
}

impl From<CredentialEnd> for Goodbye {
    fn from(end: CredentialEnd) -> Self {
        match end {
            CredentialEnd::Renewed => Self::Renewed,
            CredentialEnd::Over => Self::SignedOut,
        }
    }
}

impl Goodbye {
    /// What to send. The codes are part of the API: see `watch_events`.
    pub(super) fn frame(self) -> Option<CloseFrame> {
        let (code, reason) = match self {
            Self::Gone => return None,
            Self::ShuttingDown => (1001_u16, "the server stops"),
            Self::Unexpected => (1008, "nothing was expected from you"),
            Self::Failed => (1011, "try again later"),
            Self::Renewed => (1012, "connect again"),
            Self::TooSlow => (1013, "too much was waiting"),
            Self::SignedOut => (4401, "signed out"),
            Self::Removed => (4403, "no longer a member"),
            Self::WorkspaceDeleted => (4404, "the workspace is gone"),
        };
        Some(CloseFrame {
            code: code.into(),
            reason: reason.into(),
        })
    }

    /// How long the client has to read what was sent before, and to answer. A server that stops has less
    /// time, and whoever went away needs none.
    pub(super) fn patience(self) -> Duration {
        match self {
            Self::Gone | Self::ShuttingDown => Duration::from_secs(1),
            Self::Unexpected
            | Self::Failed
            | Self::Renewed
            | Self::TooSlow
            | Self::SignedOut
            | Self::Removed
            | Self::WorkspaceDeleted => Duration::from_secs(5),
        }
    }
}
