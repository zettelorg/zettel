//! The server's error type. A failing handler returns [`ApiError`], which is
//! sent as an [`ApiErrorBody`] with the status its code implies.
//!
//! To extend it: add an [`ApiErrorCode`] variant in `zettel-api` (then the
//! table of statuses here fails to compile until the variant has one), add
//! a constructor here, or add `impl From<SourceError> for ApiError` next to the
//! error's source so handlers can use `?`.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use utoipa::openapi::{self, Content, Ref, RefOr, ResponseBuilder};
use utoipa::{IntoResponses, ToResponse, ToSchema as _};
use zettel_api::{ApiErrorBody, ApiErrorCode, Made, StoredFile};
use zettel_db::Refusal;
use zettel_doc::markdown::file_line;

/// In how many seconds to try again what is `unavailable`. Postgres is back within some seconds after a restart, and
/// whoever comes too early hears the same once more.
const UNAVAILABLE_FOR: u64 = 2;

/// A failed API request: a machine-readable code plus a human message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    code: ApiErrorCode,
    message: String,
    /// The part of the request that has to change.
    field: Option<String>,
    /// What the change made that is not made again, or what is there although the request failed.
    made: Option<Made>,
    /// Seconds, for the `Retry-After` header.
    retry_after: Option<u64>,
}

impl ApiError {
    /// An error with an explicit code. One that passes by itself says when to try again.
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            field: None,
            made: None,
            retry_after: (code == ApiErrorCode::Unavailable).then_some(UNAVAILABLE_FOR),
        }
    }

    /// 409: the change was made by a request before this one, and made this.
    pub(crate) fn already_done(made: Option<Made>) -> Self {
        let Refusal { code, message } = Refusal::DONE_ALREADY;
        Self {
            made,
            ..Self::new(code, message)
        }
    }

    /// 429: too many attempts. `Retry-After` is `wait` in whole seconds,
    /// rounded up, and at least one.
    pub fn rate_limited(wait: Duration) -> Self {
        let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
        Self {
            retry_after: Some(seconds.max(1)),
            ..Self::new(
                ApiErrorCode::RateLimited,
                "too many attempts, try again later",
            )
        }
    }

    /// 429: a page takes no change at this moment, and nothing was changed.
    pub(crate) fn page_busy() -> Self {
        Self {
            retry_after: Some(1),
            ..Self::new(
                ApiErrorCode::PageBusy,
                "this page is busy with other changes, try again in a moment",
            )
        }
    }

    /// 400: the request was malformed or failed validation.
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::BadRequest, message)
    }

    /// 404: no such resource.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::NotFound, message)
    }

    /// For a change that nobody can say of whether it was stored.
    pub(crate) fn outcome_unknown() -> Self {
        Self::new(
            ApiErrorCode::OutcomeUnknown,
            "this took too long, and may be saved or not: look before you try again",
        )
    }

    /// For a file that this server goes on to fetch.
    pub(crate) fn still_coming() -> Self {
        Self::new(
            ApiErrorCode::OutcomeUnknown,
            "it is still coming: send the same request again to wait for it",
        )
    }

    /// The same for the files of a text, which waits for all of them.
    pub(crate) fn files_still_coming() -> Self {
        Self::new(
            ApiErrorCode::OutcomeUnknown,
            "nothing is written yet, because a file is still coming: send the same request again to wait for it",
        )
    }

    /// 500 with a fixed message. Log the cause before returning this; it is
    /// deliberately not sent to the client.
    pub fn internal() -> Self {
        Self::new(ApiErrorCode::Internal, "internal server error")
    }

    /// Says which part of the request the error is about.
    #[must_use]
    pub fn about(self, field: impl Into<Option<String>>) -> Self {
        Self {
            field: field.into(),
            ..self
        }
    }

    /// Puts the field, if there is one, under `parent`.
    #[must_use]
    pub fn within(self, parent: &str) -> Self {
        Self {
            field: self.field.map(|field| format!("{parent}.{field}")),
            ..self
        }
    }

    /// The same for whoever has put a file on a page all the same. The words are for a person and for a model: neither has
    /// to send the file again.
    pub(crate) fn beside(self, file: &StoredFile) -> Self {
        let (why, line) = (self.message, file_line(file));
        Self {
            message: format!(
                "{why}. The file is stored all the same, so do not send it again: it is shown where this line is in the \
                 text of the page: {line}"
            ),
            made: Some(Made::File { file_id: file.id }),
            ..self
        }
    }

    /// For a file that came with a text as `field`, and could not be had. The words say that the text is not lost with it: the
    /// same request without the file has everything else.
    #[must_use]
    pub(crate) fn of_file(self, number: usize, field: &str) -> Self {
        let field = self.field.as_deref().unwrap_or(field);
        let field = format!("files[{number}].{field}");
        let why = &self.message;
        let passes = [
            ApiErrorCode::Unavailable,
            ApiErrorCode::Internal,
            ApiErrorCode::RateLimited,
        ];
        let message = if self.code == ApiErrorCode::OutcomeUnknown {
            "nothing is written yet, because a file took too long: send the same request again"
                .to_owned()
        } else if passes.contains(&self.code) {
            format!("{why}. Nothing was written")
        } else {
            // It is about the file, and the same the next time.
            format!(
                "{why}. Nothing was written: send it again with another file, or without this one"
            )
        };
        Self {
            message,
            field: Some(field),
            ..self
        }
    }

    /// For a text that was refused after its files were stored. Whoever sends it again need not send them a second time.
    #[must_use]
    pub(crate) fn without_its_text(self, files: &[StoredFile]) -> Self {
        let lines = files.iter().enumerate();
        let lines = lines.map(|(number, file)| format!("\n`file:{number}` is {}", file_line(file)));
        let lines: String = lines.collect();
        Self {
            message: format!(
                "{}. The text was not written, but its files are stored: leave them out of `files` the next time, and put \
                 these lines into the text{lines}",
                self.message
            ),
            ..self
        }
    }

    /// The machine-readable code.
    pub fn code(&self) -> ApiErrorCode {
        self.code
    }

    /// What it says to people.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// In how many seconds to try again, if that is known.
    pub(crate) fn retry_after(&self) -> Option<u64> {
        self.retry_after
    }

    /// The HTTP status this error is sent with.
    pub fn status(&self) -> StatusCode {
        status(self.code)
    }
}

/// The HTTP status of every code. Exhaustive on purpose: a new code must
/// choose its status here. The OpenAPI document holds the same table.
pub(crate) fn status(code: ApiErrorCode) -> StatusCode {
    match code {
        ApiErrorCode::BadRequest => StatusCode::BAD_REQUEST,
        ApiErrorCode::Unauthenticated | ApiErrorCode::InvalidCredentials => {
            StatusCode::UNAUTHORIZED
        }
        ApiErrorCode::Forbidden
        | ApiErrorCode::Reauthenticate
        | ApiErrorCode::PasswordSignInOff
        | ApiErrorCode::CrossOrigin
        | ApiErrorCode::WorkspacesByAdmins
        | ApiErrorCode::WorkspacesNotLetIn
        | ApiErrorCode::NotYourImport => StatusCode::FORBIDDEN,
        ApiErrorCode::NotFound | ApiErrorCode::UnknownRoute => StatusCode::NOT_FOUND,
        ApiErrorCode::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
        ApiErrorCode::Conflict
        | ApiErrorCode::AlreadyDone
        | ApiErrorCode::EmailTaken
        | ApiErrorCode::SlugTaken
        | ApiErrorCode::WorkspaceLimit
        | ApiErrorCode::LastOwner
        | ApiErrorCode::LastAdmin
        | ApiErrorCode::LastFullAccess
        | ApiErrorCode::InheritedAccessIsWider
        | ApiErrorCode::AccessWouldChange
        | ApiErrorCode::WouldBePublic
        | ApiErrorCode::PageTrashed
        | ApiErrorCode::TitleChanged
        | ApiErrorCode::ParentTrashed
        | ApiErrorCode::PageDamaged
        | ApiErrorCode::BodyChanged
        | ApiErrorCode::ValueChanged
        | ApiErrorCode::TooManyPages
        | ApiErrorCode::ImportRunning => StatusCode::CONFLICT,
        ApiErrorCode::LinkInvalid => StatusCode::GONE,
        ApiErrorCode::PayloadTooLarge | ApiErrorCode::QuotaExceeded => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        ApiErrorCode::SearchTooBroad => StatusCode::UNPROCESSABLE_ENTITY,
        ApiErrorCode::RateLimited | ApiErrorCode::PageBusy => StatusCode::TOO_MANY_REQUESTS,
        ApiErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        ApiErrorCode::OutcomeUnknown => StatusCode::GATEWAY_TIMEOUT,
        ApiErrorCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Documents [`ApiError`] as the reusable OpenAPI response
/// `#/components/responses/ApiError`, whose body is a `$ref` to the
/// [`ApiErrorBody`] schema (the derive would inline a copy instead). Routes
/// that can fail list it as `(status = 404, response = ApiError)`.
impl<'r> ToResponse<'r> for ApiError {
    fn response() -> (&'r str, RefOr<openapi::Response>) {
        let body = Ref::from_schema_name(ApiErrorBody::name());
        let response = ResponseBuilder::new()
            .description("The request failed; `code` says why.")
            .content("application/json", Content::new(Some(body)))
            .build();
        ("ApiError", response.into())
    }
}

/// The statuses any route for a signed-in caller can fail with, for its
/// `responses(..)`. It adds the ones that are its own.
pub(crate) struct Refusals;

impl IntoResponses for Refusals {
    fn responses() -> BTreeMap<String, RefOr<openapi::Response>> {
        failures(&["400", "401", "403", "404", "429", "500", "503", "504"])
    }
}

/// The same for a route anyone may call.
pub(crate) struct PublicRefusals;

impl IntoResponses for PublicRefusals {
    fn responses() -> BTreeMap<String, RefOr<openapi::Response>> {
        failures(&["400", "429", "500", "503", "504"])
    }
}

fn failures(statuses: &[&str]) -> BTreeMap<String, RefOr<openapi::Response>> {
    let (name, _) = ApiError::response();
    let shared = Ref::from_response_name(name);
    statuses
        .iter()
        .map(|status| ((*status).to_owned(), RefOr::Ref(shared.clone())))
        .collect()
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let body = ApiErrorBody {
            code: self.code,
            message: self.message,
            field: self.field,
            made: self.made,
        };
        let retry_after = self
            .retry_after
            .map(|seconds| [(header::RETRY_AFTER, HeaderValue::from(seconds))]);
        // For whoever writes down what became of the request, and does not want to read the body.
        let code = Extension(self.code);
        (status, retry_after, code, Json(body)).into_response()
    }
}
