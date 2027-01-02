//! The `Change-Key` of a request: whoever sends a change names it, and it is made once.
//!
//! The key goes with whoever calls (`auth::principal`) to the transaction of the change, which stores it:
//! see `zettel_db::NamedChange`. What the second request is told comes from here, whatever stopped it.

use std::convert::Infallible;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::{Body, Bytes};
use axum::extract::{FromRequest as _, FromRequestParts, MatchedPath, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use futures_util::TryStreamExt as _;
use serde::Deserialize as _;
use serde::de::IntoDeserializer as _;
use serde::de::value::{Error as ValueError, StrDeserializer};
use zettel_api::{ApiErrorCode, CHANGE_KEY, ChangeKey};
use zettel_db::{DbError, NameOfChange, NamedChange};
use zettel_ops::{Audience, Body as Sent, Effect};

use super::extract::is_json;
use crate::app_error::AppError;
use crate::auth::principal;
use crate::content;
use crate::openapi::operation;
use crate::{ApiError, AppState};

/// Names the change that a request asks for, and says so if it was made before.
///
/// Its JSON body tells one change from another. Of a file only the size does, because the bytes go on as they
/// come: the address has to say what else there is to say.
pub(super) async fn name_change(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let key = change_key(request.headers())?;
    let route = request.extensions().get::<MatchedPath>();
    let route = route.map_or("", MatchedPath::as_str);
    let operation = operation(request.method(), route)?;
    let operation = operation.filter(|it| it.effect != Effect::Read);
    let (Some(key), Some(operation)) = (key, operation) else {
        return Ok(next.run(request).await);
    };
    let (mut parts, body) = request.into_parts();
    let address = parts.uri.path_and_query().map_or("", |it| it.as_str());
    let mut change = NameOfChange::begin(key, parts.method.as_str(), address);
    let body = if content::is_whole_page(operation.id.as_str()) {
        let Some(caller) = principal(&parts, &state).await? else {
            return by_nobody((parts, body), change, &state, next).await;
        };
        let sent = (&mut parts, body);
        content::name_text(&state, &caller, sent, |piece| change.add(piece)).await?;
        Body::empty()
    } else {
        let (body, read) = read_all(&parts, body, operation.body.clone()).await?;
        change.add(&read);
        body
    };
    let change = change.end();
    parts.extensions.insert(change);
    let asked = parts.clone();
    let response = next.run(Request::from_parts(parts, body)).await;
    unless_done(response, &asked, change, &state).await
}

/// The same for the text of a page from somebody who is not known, as whoever was signed out since they sent it the
/// first time. The route refuses them and lets the bytes go by without keeping any, and they are named on their way.
async fn by_nobody(
    (parts, body): (Parts, Body),
    change: NameOfChange,
    state: &AppState,
    next: Next,
) -> Result<Response, AppError> {
    let change = Arc::new(Mutex::new(change));
    let naming = Arc::clone(&change);
    let pieces = body.into_data_stream().inspect_ok(move |piece| {
        let mut change = naming.lock().unwrap_or_else(PoisonError::into_inner);
        change.add(piece);
    });
    let mut asked = parts.clone();
    let request = Request::from_parts(parts, Body::from_stream(pieces));
    let response = next.run(request).await;
    let change = change
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let change = change.end();
    asked.extensions.insert(change);
    unless_done(response, &asked, change, state).await
}

/// The answer to a request, or that its change was made before, if it was refused for whatever reason.
///
/// Whoever sends a change again takes a refusal for the news that it was never made. So if nobody can look now, that
/// is the answer, and not the refusal.
///
/// That a file is still coming is no refusal. It is so until whoever asked comes again, and the same request finds what became of
/// it: also if the file is being stored at this very moment, when nobody could say of its change whether it was made.
async fn unless_done(
    response: Response,
    asked: &Parts,
    change: NamedChange,
    state: &AppState,
) -> Result<Response, AppError> {
    let code = response.extensions().get::<ApiErrorCode>();
    if !response.status().is_client_error() || code == Some(&ApiErrorCode::StillFetching) {
        return Ok(response);
    }
    Ok(done_already(asked, change, state)
        .await?
        .unwrap_or(response))
}

/// What of a body tells one change from another, and the body again for the handler.
async fn read_all(parts: &Parts, body: Body, sent: Sent) -> Result<(Body, Bytes), AppError> {
    Ok(match sent {
        Sent::Bytes => (body, length(&parts.headers)),
        Sent::Json(_) | Sent::None if is_json(&parts.headers) => {
            let whole = Request::from_parts(parts.clone(), body);
            let bytes = Bytes::from_request(whole, &()).await?;
            (Body::from(bytes.clone()), bytes)
        }
        Sent::Json(_) | Sent::None => (body, Bytes::new()),
    })
}

/// What to say to a request whose change was made before. A refusal can have any reason then: whoever left
/// a workspace is not in it the second time, whoever changed their password has another session, and a link
/// that made an account is used up. `None` if it was not made.
async fn done_already(
    asked: &Parts,
    change: NamedChange,
    state: &AppState,
) -> Result<Option<Response>, AppError> {
    let caller = principal(asked, state).await?;
    let mut done = None;
    if let Some(caller) = &caller {
        done = state.db().done_already(caller).await?;
    }
    // Somebody else may be signed in at this browser, who opens a link that is for another account.
    if done.is_none() && (caller.is_none() || is_for_anybody(asked)) {
        done = state.db().done_already_by_somebody(change).await?;
    }
    Ok(done.map(|done| ApiError::already_done(done.made).into_response()))
}

/// How large a file is, as whoever sends it says.
fn length(headers: &HeaderMap) -> Bytes {
    let length = headers.get(header::CONTENT_LENGTH);
    length.map_or_else(Bytes::new, |length| {
        Bytes::copy_from_slice(length.as_bytes())
    })
}

fn is_for_anybody(asked: &Parts) -> bool {
    let route = asked.extensions.get::<MatchedPath>();
    let route = route.map_or("", MatchedPath::as_str);
    let operation = operation(&asked.method, route).ok().flatten();
    operation.is_some_and(|operation| operation.audience == Audience::Public)
}

/// How the request names its change, for a route whose caller holds a link and nothing else. Everybody who
/// is signed in brings it along.
#[derive(Debug)]
pub(crate) struct Named(pub(crate) Option<NamedChange>);

impl<S: Sync> FromRequestParts<S> for Named {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(Self(parts.extensions.get().copied()))
    }
}

/// Why nobody can say whether a change was made before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unsaid {
    /// Nobody knows yet whether it is stored.
    NotOver,
    /// The database did not say.
    NotAnswered,
}

/// Whether the change that a request asks for was made before, by its key alone: for somebody who is not known, at an
/// address that does not say all. No route is found for that, so [`name_change`] has no name for the change.
pub(super) async fn made_before(
    method: &Method,
    headers: &HeaderMap,
    state: &AppState,
) -> Result<bool, Unsaid> {
    // A key that cannot be read is that of no change.
    let key = change_key(headers).ok().flatten();
    let Some(key) = key.filter(|_| !method.is_safe()) else {
        return Ok(false);
    };
    match state.db().done_already_with_key(key).await {
        Ok(done) => Ok(done.is_some()),
        Err(DbError::OutcomeUnknown(_)) => Err(Unsaid::NotOver),
        Err(DbError::Unavailable(_)) => Err(Unsaid::NotAnswered),
        Err(
            error @ (DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_)),
        ) => {
            tracing::error!(?error, "nobody could look whether a change was made before");
            Err(Unsaid::NotAnswered)
        }
    }
}

fn change_key(headers: &HeaderMap) -> Result<Option<ChangeKey>, AppError> {
    let mut keys = headers.get_all(CHANGE_KEY).iter();
    let (Some(key), more) = (keys.next(), keys.next()) else {
        return Ok(None);
    };
    let key = key.to_str().ok().filter(|_| more.is_none()).and_then(read);
    key.map(Some).ok_or_else(|| {
        let message = format!("`{CHANGE_KEY}` must be one UUID, a new one for each change");
        AppError::bad_request(CHANGE_KEY, message)
    })
}

/// By the rule for every id in JSON.
fn read(key: &str) -> Option<ChangeKey> {
    let key: StrDeserializer<'_, ValueError> = key.into_deserializer();
    ChangeKey::deserialize(key).ok()
}
