//! What a tool answers, inside of what the protocol puts around it.
//!
//! `rmcp` takes an answer as a tree of values and writes all of it down, twice: as text and as JSON, because some
//! clients read only the one, some only the other. With a long page that is twenty times what the page has, for
//! everybody who asks at the same time. So `rmcp` gets a mark in its place, and the answer is written where the mark
//! is while it is sent.

use std::convert::Infallible;
use std::iter::once;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use futures_util::stream;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::reply::Reply;
use crate::written::as_text;

/// The place of a request for the answer of its tool. Clones share it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Envelope(Arc<Mutex<Option<Marked>>>);

#[derive(Debug)]
struct Marked {
    /// Nobody can guess it, so nothing that a client sends looks like it.
    mark: String,
    reply: Reply,
}

impl Envelope {
    /// Keeps the answer, and gives back what stands for it: an object as well, because the older versions of the
    /// protocol know nothing else.
    pub(crate) fn keep(&self, reply: Reply) -> Value {
        let mark = Uuid::now_v7().to_string();
        let stands_for_it = Map::from_iter([(mark.clone(), true.into())]).into();
        let kept = Marked { mark, reply };
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(kept);
        stands_for_it
    }

    fn take(&self) -> Option<Marked> {
        let kept = self.0.lock();
        kept.unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Gives a request its [`Envelope`], and writes what was put in it into the response.
pub(crate) async fn fill(mut request: Request, next: Next) -> Response {
    let envelope = Envelope::default();
    request.extensions_mut().insert(envelope.clone());
    let response = next.run(request).await;
    let Some(kept) = envelope.take() else {
        return response;
    };
    filled(response, kept).await.unwrap_or_else(|| {
        tracing::error!("an answer does not fit into what the protocol puts around it");
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    })
}

async fn filled(response: Response, Marked { mark, reply }: Marked) -> Option<Response> {
    let (mut parts, around) = response.into_parts();
    // It is in memory already.
    let around = to_bytes(around, usize::MAX).await.ok()?;
    let around = Around::of(&around, &mark)?;
    let length = reply.length();
    let signs = around.before.len() + around.between.len() + around.after.len();
    let length = signs + length.as_text + length.plain;
    parts
        .headers
        .insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    let text = reply.clone().written().map(|piece| as_text(&piece));
    let pieces = once(around.before)
        .chain(text)
        .chain(once(around.between))
        .chain(reply.written())
        .chain(once(around.after));
    let pieces = stream::iter(pieces.map(Ok::<_, Infallible>));
    Some(Response::from_parts(parts, Body::from_stream(pieces)))
}

/// What is around the two places of an answer: first that within a text, then that of the value itself.
#[derive(Debug)]
struct Around {
    before: Bytes,
    between: Bytes,
    after: Bytes,
}

impl Around {
    fn of(all: &Bytes, mark: &str) -> Option<Self> {
        let mut parts = std::str::from_utf8(all).ok()?.split(mark);
        let (before, between, after) = (parts.next()?, parts.next()?, parts.next()?);
        // The mark is the name of a field, and what stands for the answer is all of the object that has it.
        let before = before.strip_suffix(r#"{\""#)?;
        let between = between.strip_prefix(r#"\":true}"#)?.strip_suffix(r#"{""#)?;
        let after = after.strip_prefix(r#"":true}"#)?;
        let part = |part: &str| all.slice_ref(part.as_bytes());
        parts.next().is_none().then(|| Self {
            before: part(before),
            between: part(between),
            after: part(after),
        })
    }
}
