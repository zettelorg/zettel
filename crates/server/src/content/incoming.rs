//! The text of a page that somebody sends, up to 8 MiB of it.
//!
//! In memory that can be a hundred times as much, and whoever sends it need not be somebody who may write there. So
//! every route that takes one takes a [`PageText`], and there is one way to get that, in this order:
//!
//! 1. who sends it may write on the page, or the bytes go by without being kept;
//! 2. the account has no other large text here ([`receive`]), and the bytes are taken in, if they come fast enough;
//! 3. there is memory for what they become, which is told by the number of values in them;
//! 4. they are read.
//!
//! All other routes take 1 MiB at most, and no more values than `http::check_values` lets through.

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, HttpBody as _};
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts as _, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use bytes::{Bytes, BytesMut};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use zettel_api::{PageId, UserId, WIRE_LIMITS, WorkspaceId};
use zettel_db::{DbError, Principal, Scope};

use super::memory::{check_new, claim, sending, whose};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::http::lines::Turn;
use crate::http::speed::{Patience, Speed};
use crate::http::{BODY_LIMIT, Documented, PathParams, is_json, weigh_request};
use crate::pages::PagePath;
use crate::{AppState, Lane};

/// Up to this size a text is read at once, which takes less than a millisecond.
const QUICK: usize = 64 << 10;

/// For a text that keeps one of the few places from others. Whoever stops loses it after five seconds, and whoever
/// is too slow after five more. On a line of 256 kbit/s twice as much comes as has to.
const PATIENCE: Patience = Patience {
    silence: Duration::from_secs(5),
    window: Duration::from_secs(5),
};

/// What somebody who may write on a page has sent for it.
#[derive(Debug)]
pub(crate) struct PageText<T> {
    pub(super) scope: Scope,
    pub(super) page_id: PageId,
    pub(super) text: T,
    /// Keep it until the text is stored: then an account has one large text here at a time.
    pub(super) turn: Option<Arc<Turn>>,
}

/// The bytes of a request, once it is known that its sender may write.
#[derive(Debug, Clone)]
struct Incoming {
    bytes: Bytes,
    turn: Option<Arc<Turn>>,
}

/// In the place of [`Incoming`], when the sender may not write.
#[derive(Debug, Clone, Copy)]
struct WentBy;

impl<T: DeserializeOwned + Send + 'static> FromRequest<AppState> for PageText<T> {
    type Rejection = AppError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, AppError> {
        let (mut parts, body) = request.into_parts();
        let (scope, page_id) = match may_write(&mut parts, state).await {
            Ok(found) => found,
            Err(refusal) => {
                // Whoever sends without a pause hears the answer only then.
                let_go_by(body, |_| ()).await;
                return Err(refusal);
            }
        };
        if parts.extensions.get::<WentBy>().is_some() {
            // They have got the right since. Nothing was changed, and the same can be sent again.
            return Err(AppError::PageBusy);
        }
        if !is_json(&parts.headers) {
            return Err(AppError::no_json());
        }
        let Incoming { bytes, turn } = match parts.extensions.remove() {
            Some(incoming) => incoming,
            None => receive(state, scope.user_id(), &parts.headers, body).await?,
        };
        let documented = Documented::of(&parts.method, &parts.extensions)?;
        let text = read(state, &scope, bytes, documented).await?;
        Ok(Self {
            scope,
            page_id,
            text,
            turn,
        })
    }
}

async fn may_write(parts: &mut Parts, state: &AppState) -> Result<(Scope, PageId), AppError> {
    let PageScoped(scope, _) = PageScoped::<AnyMember>::from_request_parts(parts, state).await?;
    let path = PathParams::<PagePath>::from_request_parts(parts, state).await?;
    let PathParams(PagePath { page_id }) = path;
    state.db().text_to_change(&scope, page_id).await?;
    Ok((scope, page_id))
}

/// Takes the bytes in. Of those that are larger than what other routes take there is one for each account. Whoever sends without
/// saying how much waits for that turn too, and keeps it only if it was much: a request can go on for long after this, for
/// the files of its text, and nobody waits for one that has a few words. A tool says nothing in a header, and has all of
/// it here.
async fn receive(
    state: &AppState,
    account: UserId,
    headers: &HeaderMap,
    body: Body,
) -> Result<Incoming, AppError> {
    let length = headers.get(header::CONTENT_LENGTH);
    let length = length.and_then(|length| length.to_str().ok()?.parse::<usize>().ok());
    let length = length.or_else(|| usize::try_from(body.size_hint().exact()?).ok());
    if length.is_none_or(is_large) {
        let turn = sending(state, account).await?;
        let bytes = in_time(body).await?;
        let turn = is_large(bytes.len()).then(|| Arc::new(turn));
        return Ok(Incoming { bytes, turn });
    }
    let mut request = Request::new(body);
    DefaultBodyLimit::max(WIRE_LIMITS.body_request_bytes).apply(&mut request);
    let bytes = Bytes::from_request(request, state).await?;
    Ok(Incoming { bytes, turn: None })
}

/// Whether other routes would not take so many bytes.
fn is_large(bytes: usize) -> bool {
    bytes > BODY_LIMIT
}

/// All of a body, if it comes fast enough.
async fn in_time(body: Body) -> Result<Bytes, AppError> {
    let (mut body, mut speed) = (body.into_data_stream(), Speed::new(PATIENCE));
    let mut text = BytesMut::new();
    while let Some(piece) = speed.next(&mut body).await? {
        if text.len() + piece.len() > WIRE_LIMITS.body_request_bytes {
            return Err(AppError::too_large());
        }
        text.extend_from_slice(&piece);
    }
    Ok(text.freeze())
}

async fn read<T: DeserializeOwned + Send + 'static>(
    state: &AppState,
    scope: &Scope,
    bytes: Bytes,
    documented: Documented,
) -> Result<T, AppError> {
    if bytes.len() <= QUICK {
        let _claim = claim(state, whose(scope), weigh_request(&bytes)).await?;
        return documented.read(&bytes);
    }
    let weigh = move || (weigh_request(&bytes), bytes);
    let (takes, bytes) = state.cpu().run(Lane::Interactive, weigh).await?;
    check_new(state, takes)?;
    let claim = claim(state, whose(scope), takes).await?;
    let read = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        documented.read(&bytes)
    });
    read.await?
}

/// Lets the body of a request go by, up to the size that one may have, and shows each piece of it.
async fn let_go_by(body: Body, mut show: impl FnMut(&[u8])) {
    let mut pieces = body.into_data_stream();
    let mut size = 0;
    while let Some(Ok(piece)) = pieces.next().await {
        size += piece.len();
        if size > WIRE_LIMITS.body_request_bytes {
            return;
        }
        show(&piece);
    }
}

/// Where a request goes, by the names that all these routes have.
#[derive(Debug, Deserialize)]
struct Target {
    workspace_id: WorkspaceId,
    page_id: PageId,
}

/// The same for a request whose change has a name, which is made of all that it says. So its bytes are needed before
/// the handler has a look at it, also if that will refuse it: it may have been done before. They are shown to `name`
/// and left for [`PageText`], or go by if their sender may not write.
pub(crate) async fn name_text(
    state: &AppState,
    caller: &Principal,
    (parts, body): (&mut Parts, Body),
    mut name: impl FnMut(&[u8]),
) -> Result<(), AppError> {
    if is_writer(state, caller, parts).await? {
        let incoming = receive(state, caller.user_id(), &parts.headers, body).await?;
        name(&incoming.bytes);
        parts.extensions.insert(incoming);
    } else {
        let_go_by(body, name).await;
        parts.extensions.insert(WentBy);
    }
    Ok(())
}

/// Only a look. What a program tries is counted and written down where the handler looks again.
async fn is_writer(
    state: &AppState,
    caller: &Principal,
    parts: &mut Parts,
) -> Result<bool, AppError> {
    let target = PathParams::<Target>::from_request_parts(parts, state).await;
    let Ok(PathParams(Target {
        workspace_id,
        page_id,
    })) = target
    else {
        return Ok(false);
    };
    let page = async {
        let scope = state.db().enter(caller, workspace_id).await?;
        state.db().text_to_change(&scope, page_id).await
    };
    match page.await {
        Ok(_) => Ok(true),
        Err(DbError::Refused(_)) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
#[path = "incoming_tests.rs"]
mod tests;
