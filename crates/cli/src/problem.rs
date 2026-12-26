//! Why a command did not do what it was asked: one line for people, a number for scripts.

use std::io;

use crate::client::ClientError;
use crate::exit::Exit;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Problem {
    /// Nothing was sent.
    #[error("{0}")]
    Usage(String),
    /// Nobody is signed in where this command has to go.
    #[error("{0}")]
    SignedOut(String),
    /// Somebody was asked and said no.
    #[error("nothing was done")]
    Declined,
    #[error("{0}")]
    Client(#[from] ClientError),
    /// Something on this machine.
    #[error("{what}: {source}")]
    Here { what: String, source: io::Error },
    #[error("{0}")]
    Other(String),
}

impl Problem {
    pub(crate) fn usage(why: impl Into<String>) -> Self {
        Self::Usage(why.into())
    }

    /// For `map_err`: what was being done when the system refused.
    pub(crate) fn here(what: impl Into<String>) -> impl FnOnce(io::Error) -> Self {
        let what = what.into();
        move |source| Self::Here { what, source }
    }

    /// Whoever reads our output has seen enough, as `head` does. That is no failure.
    pub(crate) fn is_closed_pipe(&self) -> bool {
        matches!(self, Self::Here { source, .. } if source.kind() == io::ErrorKind::BrokenPipe)
    }

    pub(crate) fn exit(&self) -> Exit {
        match self {
            Self::Usage(_) => Exit::Usage,
            Self::SignedOut(_) => Exit::SignedOut,
            Self::Client(error) => error.exit(),
            Self::Declined | Self::Here { .. } | Self::Other(_) => Exit::Other,
        }
    }
}
