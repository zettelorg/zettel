//! Request data, with the API's own error when it is not acceptable.
//!
//! A handler lists whoever calls first, then [`PathParams`], then [`Query`], and [`Body`] last. What
//! somebody sent is not looked at before it is clear that they may send it.

use std::convert::Infallible;
use std::net::IpAddr;

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Path, RawPathParams, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::form_urlencoded;
use zettel_api::{AuditEntryId, IdText, PageId, PublicConsent, SessionKind};
use zettel_db::{NewSession, SecretHash, SessionSecret};

use super::client_info;
use super::known::Documented;
use super::values::check_values;
use crate::AppState;
use crate::app_error::{AppError, BODY};

/// The JSON body, of 1 MiB at most, with no names but those of the document. It has to be sent as `application/json`,
/// which a form on another site cannot do. The text of a page can be larger, and has an extractor of its own:
/// `content::PageText`.
#[derive(Debug)]
pub(crate) struct Body<T>(pub(crate) T);

impl<S, T> FromRequest<S> for Body<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(request: Request, state: &S) -> Result<Self, AppError> {
        if !is_json(request.headers()) {
            return Err(AppError::no_json());
        }
        let documented = Documented::of(request.method(), request.extensions())?;
        let bytes = Bytes::from_request(request, state).await?;
        check_values(&bytes)?;
        documented.read(&bytes).map(Self)
    }
}

/// Reads JSON of which the document says nothing. For the body of a route there is [`Documented`].
pub(crate) fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, AppError> {
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let body = serde_path_to_error::deserialize(&mut json)?;
    json.end()
        .map_err(|trailing| AppError::bad_request(BODY, trailing.to_string()))?;
    Ok(body)
}

pub(crate) fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("application/json"))
}

/// Parameters in the path, by name. `T` need not have all of them: the workspace is read by
/// `Scoped`.
#[derive(Debug)]
pub(crate) struct PathParams<T>(pub(crate) T);

impl<S, T> FromRequestParts<S> for PathParams<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        ids_alone(parts, state).await?;
        let Path(params) = Path::from_request_parts(parts, state).await?;
        Ok(Self(params))
    }
}

/// In a path a thing is named by its id. The address of a page, which does for it in a body and in a query, has the title of
/// that page in it, and paths are written into the log.
async fn ids_alone(parts: &mut Parts, state: &(impl Send + Sync)) -> Result<(), AppError> {
    let Ok(params) = RawPathParams::from_request_parts(parts, state).await else {
        // `Path` says what is wrong with it.
        return Ok(());
    };
    let mut ids = params.iter().filter(|(name, _)| name.ends_with("_id"));
    match ids.find(|(_, id)| IdText::Id.read(id).is_none()) {
        None => Ok(()),
        Some((name, _)) => {
            let message = format!("{}, and a path takes the id alone", IdText::Id.wanted());
            Err(AppError::bad_request(name, message))
        }
    }
}

/// Parameters after the `?`, by name.
#[derive(Debug)]
pub(crate) struct Query<T>(pub(crate) T);

impl<S, T> FromRequestParts<S> for Query<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, AppError> {
        let pairs = form_urlencoded::parse(parts.uri.query().unwrap_or_default().as_bytes());
        let query = serde_urlencoded::Deserializer::new(pairs);
        Ok(Self(serde_path_to_error::deserialize(query)?))
    }
}

/// `?before=`, for the next page of a log.
#[derive(Debug, Deserialize)]
pub(crate) struct Before<Id = AuditEntryId> {
    pub(crate) before: Option<Id>,
}

/// `?after=`, for the next part of a list of pages.
#[derive(Debug, Deserialize)]
pub(crate) struct After {
    pub(crate) after: Option<PageId>,
}

/// `?public=accept`, of whatever may put a page where a public link shows it.
#[derive(Debug, Deserialize)]
pub(crate) struct Publishing {
    #[serde(default)]
    pub(crate) public: PublicConsent,
}

/// Where a request came from, for a new session and for limits.
#[derive(Debug, Clone)]
pub(crate) struct Client {
    pub(crate) ip: Option<IpAddr>,
    pub(crate) user_agent: Option<String>,
}

impl Client {
    /// A session for whoever signs in with this request, in a browser.
    pub(crate) fn new_session<'a>(
        &'a self,
        token: &'a SecretHash<SessionSecret>,
    ) -> NewSession<'a> {
        NewSession {
            token,
            ip: self.ip,
            user_agent: self.user_agent.as_deref(),
            kind: SessionKind::Browser,
        }
    }
}

impl FromRequestParts<AppState> for Client {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Infallible> {
        let info = client_info(parts, &state.config().trusted_proxies);
        Ok(Self {
            ip: info.ip,
            user_agent: info.user_agent.map(str::to_owned),
        })
    }
}
