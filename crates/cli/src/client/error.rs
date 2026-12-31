//! Why a request brought no answer to use.

use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use zettel_api::{ApiErrorCode, Made};

use super::Earlier;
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
        loss: Loss,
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
    /// A file of this machine that was to be sent.
    #[error("cannot read {path}: {why}")]
    Unreadable { path: String, why: String },
    /// The last try to make a change ended like this, which says nothing about those before it: one of them may have
    /// made it. Only [`ClientError::after`] makes it.
    #[error("{0}")]
    Repeated(Box<ClientError>),
}

/// How a request was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Loss {
    /// It is none that can be sent.
    NotSent,
    NoConnection,
    /// The connection was there and broke.
    Broke,
    TookTooLong,
}

impl Loss {
    /// Whether the server may have it, and may have done what it says.
    pub(crate) fn may_have_arrived(self) -> bool {
        match self {
            Self::NotSent | Self::NoConnection => false,
            Self::Broke | Self::TookTooLong => true,
        }
    }
}

/// Whether an answer with this status leaves open what became of a change: whoever sent it gave up, perhaps after it
/// had begun to store.
pub(super) fn is_open(status: StatusCode) -> bool {
    status.is_server_error()
}

/// What a refusal is worth that comes after other tries to make the same change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusing {
    /// The server looks whether a change with this key was made before it refuses one. So a refusal says that none of
    /// them made it.
    LooksFirst,
    /// It refuses without a look, as the endpoint for AI clients does with a message: that says nothing about the
    /// others.
    JustRefuses,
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

    /// Whether this says of every try with the same key that it did nothing, as far as whoever refuses has looked.
    fn settles(&self) -> bool {
        self.exit().is_settled()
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
            // Whatever the last one was told, a script has to look first.
            Self::Unreachable { .. } | Self::Repeated(_) => Exit::NoAnswer,
            Self::Path(_) => Exit::Usage,
            Self::Redirected { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::NoRoute(_)
            | Self::NoClient(_)
            | Self::Unreadable { .. } => Exit::Other,
        }
    }

    /// Whether the server may have done what it was asked for, although there is no answer that says so.
    pub(crate) fn may_be_done(&self) -> bool {
        match self {
            Self::Unreachable { loss, .. } => loss.may_have_arrived(),
            Self::Refused(refusal) => is_open(refusal.status),
            Self::Foreign { status, .. } => status.is_success() || is_open(*status),
            Self::TooLarge { .. } | Self::NotUnderstood { .. } | Self::Repeated(_) => true,
            Self::TooOld { .. }
            | Self::OtherVersion { .. }
            | Self::Redirected { .. }
            | Self::Path(_)
            | Self::NoRoute(_)
            | Self::NoClient(_)
            | Self::Unreadable { .. } => false,
        }
    }

    /// For a request without a complete answer.
    pub(super) fn lost(error: reqwest::Error, address: &str) -> Self {
        let loss = if error.is_builder() {
            Loss::NotSent
        } else if error.is_connect() {
            Loss::NoConnection
        } else if error.is_timeout() {
            Loss::TookTooLong
        } else {
            Loss::Broke
        };
        if error.is_timeout() {
            return Self::slow(address, loss);
        }
        let (address, why) = (address.to_owned(), chain(error));
        Self::Unreachable { address, why, loss }
    }

    /// For a request that nobody waits for any more.
    pub(super) fn too_late(address: &str) -> Self {
        Self::slow(address, Loss::TookTooLong)
    }

    fn slow(address: &str, loss: Loss) -> Self {
        let (address, why) = (address.to_owned(), "it took too long".to_owned());
        Self::Unreachable { address, why, loss }
    }

    /// How the request was lost, if it was.
    pub(super) fn loss(&self) -> Option<Loss> {
        match self {
            Self::Unreachable { loss, .. } => Some(*loss),
            Self::Refused(_)
            | Self::TooOld { .. }
            | Self::OtherVersion { .. }
            | Self::Foreign { .. }
            | Self::Redirected { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::Path(_)
            | Self::NoRoute(_)
            | Self::NoClient(_)
            | Self::Unreadable { .. }
            | Self::Repeated(_) => None,
        }
    }

    /// The same after other tries to make one change.
    pub(crate) fn after(self, earlier: Earlier, refusing: Refusing) -> Self {
        let is_told = match (earlier, refusing) {
            (Earlier::Nothing, _) => true,
            (Earlier::Perhaps, Refusing::LooksFirst) => self.may_be_done() || self.settles(),
            (Earlier::Perhaps, Refusing::JustRefuses) => self.may_be_done(),
        };
        if is_told {
            self
        } else {
            Self::Repeated(Box::new(self))
        }
    }

    /// Whether this says of every try with the same key that it did nothing.
    fn settles(&self) -> bool {
        match self {
            Self::Refused(refusal)
            | Self::TooOld { refusal, .. }
            | Self::OtherVersion { refusal, .. } => refusal.settles(),
            Self::Path(_) | Self::NoRoute(_) | Self::NoClient(_) | Self::Unreadable { .. } => true,
            Self::Foreign { .. }
            | Self::Redirected { .. }
            | Self::Unreachable { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::Repeated(_) => false,
        }
    }

    /// What the last try ended with.
    pub(crate) fn last(&self) -> &Self {
        match self {
            Self::Repeated(last) => last,
            Self::Refused(_)
            | Self::TooOld { .. }
            | Self::OtherVersion { .. }
            | Self::Foreign { .. }
            | Self::Redirected { .. }
            | Self::Unreachable { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::Path(_)
            | Self::NoRoute(_)
            | Self::NoClient(_)
            | Self::Unreadable { .. } => self,
        }
    }

    /// The refusal that the server wrote, if it wrote one.
    pub(crate) fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(refusal)
            | Self::TooOld { refusal, .. }
            | Self::OtherVersion { refusal, .. } => Some(refusal),
            Self::Repeated(last) => last.refusal(),
            Self::Foreign { .. }
            | Self::Redirected { .. }
            | Self::Unreachable { .. }
            | Self::TooLarge { .. }
            | Self::NotUnderstood { .. }
            | Self::Path(_)
            | Self::NoRoute(_)
            | Self::NoClient(_)
            | Self::Unreadable { .. } => None,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, code: &str) -> ClientError {
        let body = format!(r#"{{"code":"{code}","message":"no","field":null}}"#);
        let status = StatusCode::from_u16(status).unwrap();
        let refusal = Refusal::read(status, body.as_bytes()).unwrap();
        ClientError::Refused(Box::new(refusal))
    }

    fn unreachable(loss: Loss) -> ClientError {
        let (address, why) = ("notes".to_owned(), "refused".to_owned());
        ClientError::Unreachable { address, why, loss }
    }

    /// Nothing was sent the last time, and still it may be done.
    #[test]
    fn the_last_try_does_not_speak_for_those_before_it() {
        for error in [
            || unreachable(Loss::NoConnection),
            || unreachable(Loss::Broke),
            || unreachable(Loss::TookTooLong),
            || refused(429, "rate_limited"),
            || refused(503, "unavailable"),
            || refused(418, "of_a_newer_server"),
        ] {
            let after = error().after(Earlier::Perhaps, Refusing::LooksFirst);
            assert!(after.may_be_done(), "{after:?}");
            assert_eq!(after.exit(), Exit::NoAnswer, "{after:?}");
            assert_eq!(after.to_string(), error().to_string());
            assert_eq!(after.refusal(), error().refusal());
            let alone = error().after(Earlier::Nothing, Refusing::JustRefuses);
            assert_eq!(alone.may_be_done(), error().may_be_done(), "{alone:?}");
        }
    }

    /// It does if the server has looked for the key before it said no, and only then.
    #[test]
    fn a_refusal_after_a_look_speaks_for_all() {
        for (status, code, exit) in [
            (409, "conflict", Exit::Clash),
            (403, "forbidden", Exit::Forbidden),
            (404, "not_found", Exit::NotThere),
            (401, "unauthenticated", Exit::SignedOut),
            (409, "already_done", Exit::DoneBefore),
        ] {
            let after = refused(status, code).after(Earlier::Perhaps, Refusing::LooksFirst);
            assert!(!after.may_be_done(), "{after:?}");
            assert_eq!(after.exit(), exit);
            let after = refused(status, code).after(Earlier::Perhaps, Refusing::JustRefuses);
            assert!(after.may_be_done(), "{after:?}");
        }
    }
}
