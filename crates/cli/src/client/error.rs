//! Why a request brought no answer to use.

use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use zettel_api::{ApiErrorCode, Made};

use crate::exit::Exit;
use crate::path::PathError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ClientError {
    /// The server refused, and said why.
    #[error("{}: {}", .0.code.as_str(), .0.message)]
    Refused(Box<Refusal>),
    /// The server does not have the route: it is older than this program.
    #[error("{}", too_old(.server_version.as_deref()))]
    TooOld {
        refusal: Box<Refusal>,
        server_version: Option<String>,
    },
    /// The server refused what was sent, and it is of another version, which may take something else.
    #[error("{}: {}", .refusal.code.as_str(), .refusal.message)]
    OtherVersion {
        refusal: Box<Refusal>,
        server_version: String,
    },
    /// Something in between answered, or this is the address of something else.
    #[error(
        "{address} answered {status} with something that is not from Zettel ({what}). Check the address, and the proxy in front of it if there is one"
    )]
    Foreign {
        address: String,
        status: StatusCode,
        /// What kind of content it was.
        what: String,
    },
    #[error(
        "{address} answered {status} and points to {to}, but a redirect is not followed: a token must not go along. If the server has moved, sign in at its new address with `ztl login`"
    )]
    Redirected {
        address: String,
        status: StatusCode,
        to: String,
    },
    /// Network, TLS or time.
    #[error("no answer from {address}: {why}")]
    Unreachable {
        address: String,
        why: String,
        sent: Sent,
    },
    #[error("the answer of {address} is larger than {limit} bytes")]
    TooLarge { address: String, limit: usize },
    /// The answer has another form than the one this program was built for.
    #[error(
        "the answer to {id} is not what this ztl expects ({why}). It may be older than the server"
    )]
    NotUnderstood { id: &'static str, why: String },
    #[error("{0}")]
    Path(#[from] PathError),
    #[error("this ztl has no route called {0}")]
    NoRoute(&'static str),
    #[error("the HTTP client did not start: {0}")]
    NoClient(String),
}

/// How far a request came that has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sent {
    /// There was no connection.
    Nothing,
    /// The server may have it and may have done what it says.
    Perhaps,
}

/// The body of a refused request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) code: Code,
    pub(crate) message: String,
    pub(crate) field: Option<String>,
    /// What the change made that was done before.
    pub(crate) made: Option<Made>,
    pub(crate) status: StatusCode,
    /// What the server sent, for whoever reads JSON.
    pub(crate) sent: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Code {
    Known(ApiErrorCode),
    /// Of a server that is newer than this program.
    Unknown(String),
}

impl Code {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Known(code) => code.as_str(),
            Self::Unknown(word) => word,
        }
    }
}

/// `ApiErrorBody`, with a code that this program may not know.
#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    message: String,
    field: Option<String>,
    /// Of a newer server it can be something that this program does not know.
    made: Option<Value>,
}

impl Refusal {
    /// `None` if the answer does not come from Zettel.
    pub(crate) fn read(status: StatusCode, body: &[u8]) -> Option<Self> {
        let sent = String::from_utf8(body.to_vec()).ok()?;
        let ErrorBody {
            code,
            message,
            field,
            made,
        } = serde_json::from_str(&sent).ok()?;
        let known = ApiErrorCode::try_from(code.as_str()).ok();
        Some(Self {
            code: known.map_or(Code::Unknown(code), Code::Known),
            message,
            field,
            made: made.and_then(|made| serde_json::from_value(made).ok()),
            status,
            sent,
        })
    }

    /// Whether the change was made, by the same request before.
    pub(crate) fn is_done(&self) -> bool {
        self.code == Code::Known(ApiErrorCode::AlreadyDone)
    }

    fn exit(&self) -> Exit {
        match &self.code {
            Code::Known(code) => Exit::of_code(*code),
            Code::Unknown(_) => Exit::of_status(self.status),
        }
    }
}

impl ClientError {
    pub(crate) fn exit(&self) -> Exit {
        match self {
            Self::Refused(refusal) | Self::OtherVersion { refusal, .. } => refusal.exit(),
            Self::TooOld { .. } => Exit::TooOld,
            // What a proxy says about its own trouble is as good as no answer. Anything else it says is
            // not about our pages, so 404 does not mean that one is gone.
            Self::Foreign { status, .. } => match status.as_u16() {
                429 | 502..=504 => Exit::of_status(*status),
                _ => Exit::Other,
            },
            Self::Unreachable { .. } => Exit::NoAnswer,
            Self::Path(_) => Exit::Usage,
            Self::Redirected { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::NoRoute(_)
            | Self::NoClient(_) => Exit::Other,
        }
    }

    /// Whether the server may have done what it was asked for, although there is no answer that says so.
    pub(crate) fn may_be_done(&self) -> bool {
        match self {
            Self::Unreachable { sent, .. } => *sent == Sent::Perhaps,
            // It gave up, perhaps after it had begun to store.
            Self::Refused(refusal) => refusal.status.is_server_error(),
            Self::Foreign { status, .. } => status.is_success() || status.is_server_error(),
            Self::TooLarge { .. } | Self::NotUnderstood { .. } => true,
            Self::TooOld { .. }
            | Self::OtherVersion { .. }
            | Self::Redirected { .. }
            | Self::Path(_)
            | Self::NoRoute(_)
            | Self::NoClient(_) => false,
        }
    }

    /// The refusal that the server wrote, if it wrote one.
    pub(crate) fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(refusal)
            | Self::TooOld { refusal, .. }
            | Self::OtherVersion { refusal, .. } => Some(refusal),
            Self::Foreign { .. }
            | Self::Redirected { .. }
            | Self::Unreachable { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::Path(_)
            | Self::NoRoute(_)
            | Self::NoClient(_) => None,
        }
    }
}

fn too_old(server_version: Option<&str>) -> String {
    let server = server_version.map_or_else(
        || "the server".to_owned(),
        |version| format!("the server is version {version} and"),
    );
    format!(
        "{server} does not have this command; this ztl is version {}. Update the server, or use the \
         ztl of its version",
        crate::VERSION
    )
}

/// Everything that went wrong, from the outside in, on one line. Without the address, which the
/// caller names.
pub(crate) fn chain(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut all = vec![error.to_string()];
    let mut source = std::error::Error::source(&error);
    while let Some(inner) = source {
        let text = inner.to_string();
        if !all.iter().any(|seen| seen.contains(&text)) {
            all.push(text);
        }
        source = inner.source();
    }
    all.join(": ")
}
