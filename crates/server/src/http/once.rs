//! The `Change-Key` of a request: whoever sends a change names it, and it is made once.
//!
//! The key goes with whoever calls (`auth::principal`) to the transaction of the change, which stores it:
//! see `zettel_db::NamedChange`. What the second request is told comes from here, whatever stopped it.

use axum::body::{Body, Bytes};
use axum::extract::{FromRequest as _, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize as _;
use serde::de::IntoDeserializer as _;
use serde::de::value::{Error as ValueError, StrDeserializer};
use zettel_api::{CHANGE_KEY, ChangeKey};
use zettel_db::NamedChange;

use super::extract::is_json;
use crate::app_error::AppError;
use crate::auth::principal;
use crate::{ApiError, AppState};

/// Names the change that a request asks for, and says so if it was made before.
///
/// Only a JSON body is read here, and tells one change from another. Anything else goes on as it comes, so
/// the address has to say what is in it.
pub(super) async fn name_change(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let only_reads = matches!(*request.method(), Method::GET | Method::HEAD);
    let key = change_key(request.headers())?.filter(|_| !only_reads);
    let Some(key) = key else {
        return Ok(next.run(request).await);
    };
    let (mut parts, body) = request.into_parts();
    let (body, read) = if is_json(&parts.headers) {
        let whole = Request::from_parts(parts.clone(), body);
        let bytes = Bytes::from_request(whole, &state).await?;
        (Body::from(bytes.clone()), bytes)
    } else {
        (body, Bytes::new())
    };
    let address = parts.uri.path_and_query().map_or("", |it| it.as_str());
    let change = NamedChange::new(key, parts.method.as_str(), address, &read);
    parts.extensions.insert(change);
    let asked = parts.clone();
    let response = next.run(Request::from_parts(parts, body)).await;
    if !response.status().is_client_error() {
        return Ok(response);
    }
    Ok(done_already(&asked, &state).await.unwrap_or(response))
}

/// What to say to a request whose change was made before. A refusal can have any reason then: whoever left
/// a workspace is not in it the second time.
async fn done_already(asked: &Parts, state: &AppState) -> Option<Response> {
    let caller = principal(asked, state).await.ok()??;
    // If nobody can say so now, the refusal stands: nothing was changed either way.
    let done = state.db().done_already(&caller).await.ok()??;
    Some(ApiError::already_done(done.made).into_response())
}

fn change_key(headers: &HeaderMap) -> Result<Option<ChangeKey>, AppError> {
    let mut keys = headers.get_all(CHANGE_KEY).iter();
    let (Some(key), more) = (keys.next(), keys.next()) else {
        return Ok(None);
    };
    let key = key.to_str().ok().filter(|_| more.is_none()).and_then(read);
    key.map(Some).ok_or_else(|| AppError::BadRequest {
        message: format!("`{CHANGE_KEY}` must be one UUID with hyphens, a new one for each change"),
        field: Some(CHANGE_KEY.to_owned()),
    })
}

/// By the rule for every id in JSON.
fn read(key: &str) -> Option<ChangeKey> {
    let key: StrDeserializer<'_, ValueError> = key.into_deserializer();
    ChangeKey::deserialize(key).ok()
}
