//! The typed error every fallible handler returns.
//!
//! Classification (which variant) is separate from presentation (the single
//! conversion to [`ApiError`] below), so the wire format can change in one
//! place without touching any handler.

use std::fmt;
use std::time::Duration;

use axum::extract::path::ErrorKind;
use axum::extract::rejection::{BytesRejection, PathRejection};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use zettel_api::{ApiErrorCode, StoredFile, WrongBody, WrongField, WrongLimit};
use zettel_db::{DbError, NotBuilt, Refusal};

use crate::auth::HashError;
use crate::http::LostConnection;
use crate::{ApiError, CpuPanic};

/// What a client is told while the database is away, starts again, or is too busy for what was asked.
const NO_DATABASE: &str = "the database does not answer at the moment, try again in a few seconds";

/// What is wrong when no part of a body can be named: it is no JSON, or no object, or the file in it is not whole.
pub(crate) const BODY: &str = "body";

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AppError {
    /// The client sent something unacceptable: a body that is not JSON, or
    /// JSON that fails validation (e.g. an empty name). Always 400.
    #[error("{message}")]
    BadRequest {
        message: String,
        /// Which part of the request has to change: a field of the body, a name in the query or in the path, a header,
        /// or [`BODY`].
        field: String,
    },
    /// A database operation failed. The status depends on how: see the
    /// conversion to [`ApiError`].
    #[error(transparent)]
    Database(#[from] DbError),
    /// The caller, or everyone together, tries too often. Always 429.
    #[error("too many attempts")]
    RateLimited {
        /// How long to wait before the next attempt can succeed.
        wait: Duration,
    },
    /// A page takes no change at this moment. Always 429, and nothing was changed.
    #[error("the page is busy")]
    PageBusy,
    /// There is no index to search in. Always 503.
    #[error("search is not available")]
    SearchUnavailable(#[source] anyhow::Error),
    /// A failure of something that was a part of the request, called `parent`
    /// there. See [`AppError::within`].
    #[error("{error}")]
    Within {
        parent: &'static str,
        error: Box<AppError>,
    },
    /// A failure about one field of the request, which whoever found it did not know. See [`AppError::about`].
    #[error("{error}")]
    About {
        field: &'static str,
        error: Box<AppError>,
    },
    /// Something is wrong with one of the files that came with a text. `number` is its place among them.
    #[error("{error}")]
    OfFile { number: u8, error: Box<AppError> },
    /// These files are on their page, and what was to show them there failed. So whoever is told need not send them again.
    #[error("{error}")]
    NotShown {
        files: Vec<StoredFile>,
        error: Box<AppError>,
    },
    /// What a task has found, which others may have been told too. Its cause is in the log already.
    #[error("{}", .0.message())]
    Told(ApiError),
    /// A failure that only a bug or a broken machine can cause.
    #[error("request failed")]
    Internal(#[source] anyhow::Error),
}

impl AppError {
    /// 400 for one part of the request.
    pub(crate) fn bad_request(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::BadRequest {
            message: message.into(),
            field: field.into(),
        }
    }

    /// For a handler that passes a part of its body on: the database only knows
    /// `email`, and the client sent `account.with.email`. Without this, a
    /// taken address and a malformed one would name different fields.
    pub(crate) fn within(self, parent: &'static str) -> Self {
        Self::Within {
            parent,
            error: Box::new(self),
        }
    }

    /// Names the field that has to change, in place of any other.
    pub(crate) fn about(self, field: &'static str) -> Self {
        Self::About {
            field,
            error: Box::new(self),
        }
    }

    /// Whether something that this needs is not written yet, here or in the database's crate.
    fn is_stub(&self) -> bool {
        match self {
            Self::Within { error, .. }
            | Self::About { error, .. }
            | Self::OfFile { error, .. }
            | Self::NotShown { error, .. } => error.is_stub(),
            Self::Internal(cause) | Self::Database(DbError::Internal(cause)) => {
                cause.chain().any(|cause| cause.is::<NotBuilt>())
            }
            Self::Database(
                DbError::Unavailable(_)
                | DbError::OutcomeUnknown(_)
                | DbError::Constraint { .. }
                | DbError::Refused(_)
                | DbError::RefusedNamed { .. },
            )
            | Self::BadRequest { .. }
            | Self::RateLimited { .. }
            | Self::PageBusy
            | Self::Told(_)
            | Self::SearchUnavailable(_) => false,
        }
    }

    /// Whether the database went away in the middle of it, so that the same can work over another connection. Whoever
    /// only reads may ask at once: see `http/again.rs`.
    fn has_lost_its_connection(&self) -> bool {
        match self {
            Self::Within { error, .. }
            | Self::About { error, .. }
            | Self::OfFile { error, .. }
            | Self::NotShown { error, .. } => error.has_lost_its_connection(),
            Self::Database(error) => error.is_lost_connection(),
            Self::BadRequest { .. }
            | Self::RateLimited { .. }
            | Self::PageBusy
            | Self::Told(_)
            | Self::SearchUnavailable(_)
            | Self::Internal(_) => false,
        }
    }

    pub(crate) fn no_json() -> Self {
        let message = "expected a JSON body with `Content-Type: application/json`";
        Self::bad_request(header::CONTENT_TYPE.as_str(), message)
    }

    /// For a request with more bytes than its route takes.
    pub(crate) fn too_large() -> Self {
        let message = "the request body is too large";
        Self::refused(ApiErrorCode::PayloadTooLarge, message)
    }

    /// A refusal with fixed text.
    pub(crate) fn refused(code: ApiErrorCode, message: &'static str) -> Self {
        Refusal::new(code, message).into()
    }
}

impl From<HashError> for AppError {
    fn from(error: HashError) -> Self {
        match error {
            // The queue is empty again in about this time.
            HashError::Busy => Self::RateLimited {
                wait: Duration::from_secs(2),
            },
            HashError::Failed(cause) => Self::Internal(cause),
        }
    }
}

impl From<CpuPanic> for AppError {
    fn from(panic: CpuPanic) -> Self {
        Self::Internal(panic.into())
    }
}

impl From<getrandom::Error> for AppError {
    fn from(error: getrandom::Error) -> Self {
        Self::Internal(error.into())
    }
}

impl From<Refusal> for AppError {
    fn from(refusal: Refusal) -> Self {
        Self::Database(refusal.into())
    }
}

impl From<WrongField> for AppError {
    fn from(wrong: WrongField) -> Self {
        Self::bad_request(wrong.field, wrong.message)
    }
}

impl From<WrongBody> for AppError {
    fn from(wrong: WrongBody) -> Self {
        Self::BadRequest {
            message: wrong.to_string(),
            field: wrong.field(),
        }
    }
}

impl From<WrongLimit> for AppError {
    fn from(wrong: WrongLimit) -> Self {
        Self::BadRequest {
            message: wrong.to_string(),
            field: WrongLimit::FIELD.to_owned(),
        }
    }
}

impl From<PathRejection> for AppError {
    fn from(rejection: PathRejection) -> Self {
        if let PathRejection::FailedToDeserializePathParams(failed) = &rejection
            && let ErrorKind::DeserializeError { key, .. }
            | ErrorKind::ParseErrorAtKey { key, .. }
            | ErrorKind::InvalidUtf8InPathParam { key } = failed.kind()
        {
            return Self::bad_request(key, rejection.body_text());
        }
        Self::bad_request("path", rejection.body_text())
    }
}

impl From<BytesRejection> for AppError {
    fn from(rejection: BytesRejection) -> Self {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            return Self::too_large();
        }
        Self::bad_request(BODY, rejection.body_text())
    }
}

/// A body that is not the expected JSON. The message is the validation error,
/// e.g. "name must not be empty at line 1 column 19", and the field says where.
impl From<serde_path_to_error::Error<serde_json::Error>> for AppError {
    fn from(error: serde_path_to_error::Error<serde_json::Error>) -> Self {
        unread(error, BODY)
    }
}

/// The same for a query.
impl From<serde_path_to_error::Error<serde_urlencoded::de::Error>> for AppError {
    fn from(error: serde_path_to_error::Error<serde_urlencoded::de::Error>) -> Self {
        unread(error, "query")
    }
}

/// `whole` is the field if the error is about none of those inside.
fn unread(error: serde_path_to_error::Error<impl fmt::Display>, whole: &str) -> AppError {
    let path = error.path().to_string();
    // How the crate writes the whole itself.
    let path = (path != ".").then_some(path);
    let message = error.into_inner().to_string();
    let field = match (path, missing(&message)) {
        (Some(within), Some(field)) => format!("{within}.{field}"),
        (Some(path), None) => path,
        (None, field) => field.unwrap_or(whole).to_owned(),
    };
    AppError::bad_request(field, message)
}

/// The field that is not there, if that is what the message is about. The path only leads to the object that lacks it, and
/// `serde` tells the name in words alone.
fn missing(message: &str) -> Option<&str> {
    let rest = message.strip_prefix("missing field `")?;
    Some(rest.split_once('`')?.0)
}

// The one place that decides what an error looks like on the wire: every
// variant becomes an `ApiError`, i.e. a typed `ApiErrorBody`. Server-side
// failures are logged with their cause and sent with a fixed message, so
// internals never reach the client.
impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::BadRequest { message, field } => Self::bad_request(message).about(field),
            AppError::RateLimited { wait } => Self::rate_limited(wait),
            AppError::PageBusy => Self::page_busy(),
            AppError::SearchUnavailable(cause) => {
                tracing::error!(error = ?cause, "a search has no answer");
                Self::new(
                    ApiErrorCode::Unavailable,
                    "search is not available at the moment, try again in a few seconds",
                )
            }
            AppError::Within { parent, error } => Self::from(*error).within(parent),
            AppError::About { field, error } => Self::from(*error).about(field.to_owned()),
            AppError::OfFile { number, error } => Self::from(*error).of_file(number),
            AppError::NotShown { files, error } => Self::from(*error).beside(&files),
            AppError::Told(told) => told,
            AppError::Database(DbError::Unavailable(cause)) => {
                tracing::error!(error = ?cause, "database unavailable");
                Self::new(ApiErrorCode::Unavailable, NO_DATABASE)
            }
            AppError::Database(DbError::OutcomeUnknown(cause)) => {
                tracing::error!(error = ?cause, "a change may or may not be stored");
                Self::outcome_unknown()
            }
            // `%cause`, not `?cause`: only `Display` is sure to leave the
            // rejected row out.
            AppError::Database(DbError::Constraint { constraint, cause }) => {
                tracing::info!(?constraint, error = %cause, "a constraint rejected the request");
                Self::new(constraint.code(), constraint.message())
                    .about(constraint.field().map(str::to_owned))
            }
            AppError::Database(DbError::Refused(refusal)) => {
                Self::new(refusal.code, refusal.message).about(refusal.field.map(str::to_owned))
            }
            AppError::Database(DbError::RefusedNamed { refusal, named }) => {
                Self::new(refusal.code, named.says(refusal)).about(named.field().to_owned())
            }
            AppError::Database(DbError::Internal(cause)) | AppError::Internal(cause) => {
                tracing::error!(error = ?cause, "request failed");
                Self::internal()
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let is_stub = self.is_stub();
        let has_lost_its_connection = self.has_lost_its_connection();
        let mut response = ApiError::from(self).into_response();
        if is_stub {
            response.extensions_mut().insert(NotBuilt);
        }
        if has_lost_its_connection {
            response.extensions_mut().insert(LostConnection);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Mutex;

    use zettel_db::Constraint;

    use super::*;

    fn sent(error: DbError) -> ApiError {
        AppError::from(error).into()
    }

    /// Whoever writes a handler before the function of the database that it calls has a stub still.
    #[test]
    fn what_is_not_written_yet_is_marked_wherever_it_is() {
        let is_marked = |error: AppError| {
            let response = error.into_response();
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            response.extensions().get::<NotBuilt>().is_some()
        };
        let in_database = || DbError::Internal(NotBuilt.into());
        assert!(is_marked(AppError::Internal(NotBuilt.into())));
        assert!(is_marked(
            AppError::Internal(NotBuilt.into()).within("account")
        ));
        assert!(is_marked(in_database().into()));
        // As the database's own errors for saving and for the bytes of files hold it.
        let wrapped = zettel_db::body::SaveError::Failed(in_database());
        assert!(is_marked(AppError::Internal(wrapped.into())));
        let bug = || anyhow::anyhow!("a bug");
        assert!(!is_marked(AppError::Internal(bug())));
        assert!(!is_marked(DbError::Internal(bug()).into()));
    }

    /// Like a Postgres error: `Debug` holds the rejected row, `Display` does not.
    #[derive(Debug, thiserror::Error)]
    #[error("violates unique constraint \"workspaces_slug_key\"")]
    struct Rejected {
        detail: &'static str,
    }

    /// Runs `f` and returns what it logged. The pipe's writer goes away with
    /// the subscriber, so the read ends.
    fn logged(f: impl FnOnce()) -> String {
        let (reader, writer) = io::pipe().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(Mutex::new(writer))
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, f);
        io::read_to_string(reader).unwrap()
    }

    #[test]
    fn a_constraint_violation_has_its_own_code_and_a_fixed_message() {
        let constraint = Constraint::SlugTaken;
        let cause = Rejected {
            detail: "Key (slug)=(secret) already exists.",
        };
        assert!(format!("{cause:?}").contains(cause.detail));
        let log = logged(|| {
            let error = DbError::Constraint {
                constraint,
                cause: cause.into(),
            };
            let want = ApiError::new(ApiErrorCode::SlugTaken, constraint.message())
                .about("slug".to_owned());
            assert_eq!(sent(error), want);
        });
        assert!(log.contains("INFO"), "{log}");
        assert!(log.contains("violates unique constraint"), "{log}");
        assert!(!log.contains("secret"), "{log}");
    }

    #[test]
    fn a_field_is_named_the_way_the_client_sent_it() {
        let taken = || DbError::Constraint {
            constraint: Constraint::EmailTaken,
            cause: anyhow::anyhow!("x"),
        };
        let want = ApiError::new(ApiErrorCode::EmailTaken, Constraint::EmailTaken.message());
        let field = |name: &str| want.clone().about(name.to_owned());
        assert_eq!(sent(taken()), field("email"));
        let within = AppError::from(taken()).within("account.with");
        assert_eq!(ApiError::from(within), field("account.with.email"));
        let whole = AppError::from(Refusal::NO_PAGE).within("account.with");
        let no_page = ApiError::new(Refusal::NO_PAGE.code, Refusal::NO_PAGE.message);
        assert_eq!(ApiError::from(whole), no_page);
    }

    #[test]
    fn a_field_that_is_missing_is_named_as_well_as_one_that_is_wrong() {
        #[derive(Debug, serde::Deserialize)]
        struct Outer {
            #[serde(rename = "inner")]
            _inner: Option<Inner>,
            #[serde(rename = "name")]
            _name: String,
        }
        #[derive(Debug, serde::Deserialize)]
        struct Inner {
            #[serde(rename = "id")]
            _id: u8,
        }
        let field = |json: &str| {
            let error = crate::http::parse::<Outer>(json.as_bytes()).unwrap_err();
            let AppError::BadRequest { field, .. } = error else {
                panic!("{error:?}");
            };
            field
        };
        for (json, named) in [
            ("{}", "name"),
            (r#"{ "inner": {}, "name": "" }"#, "inner.id"),
            (r#"{ "inner": { "id": "x" }, "name": "" }"#, "inner.id"),
            (r#"{ "name": 1 }"#, "name"),
            ("[]", BODY),
            ("", BODY),
            ("{} {}", "name"),
            (r#"{ "name": "" } {}"#, BODY),
        ] {
            assert_eq!(field(json), named, "{json}");
        }
    }

    #[test]
    fn database_causes_are_never_sent() {
        let cause = || anyhow::anyhow!("relation \"secret\" does not exist");
        assert_eq!(sent(DbError::Internal(cause())), ApiError::internal());
        let internal = ApiError::from(AppError::Internal(cause()));
        assert_eq!(internal, ApiError::internal());
        assert_eq!(
            sent(DbError::Unavailable(cause())),
            ApiError::new(ApiErrorCode::Unavailable, NO_DATABASE)
        );
    }
}
