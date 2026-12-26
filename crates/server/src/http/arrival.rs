//! Whether the server still waits for a request, or has begun to do what it asks for.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes, HttpBody};
use hyper::body::{Frame, SizeHint};

/// Knows whether somebody waits for more of a body at this moment. Clones share it.
///
/// Whoever does so has not begun with what the request is about: a handler has the whole body before anything else.
/// Only files are taken in while something is stored, and they have limits of their own.
#[derive(Debug, Clone, Default)]
pub(super) struct Arrival(Arc<AtomicBool>);

impl Arrival {
    /// The same body, looked at from here.
    pub(super) fn of(&self, body: Body) -> Body {
        let is_awaited = Arc::clone(&self.0);
        Body::new(Watched { body, is_awaited })
    }

    /// Whether the end of the body is what everything waits for.
    pub(super) fn is_awaited(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

struct Watched {
    body: Body,
    is_awaited: Arc<AtomicBool>,
}

impl HttpBody for Watched {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let polled = Pin::new(&mut self.body).poll_frame(context);
        self.is_awaited
            .store(polled.is_pending(), Ordering::Relaxed);
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// Whoever gives a body up does not wait for it any more.
impl Drop for Watched {
    fn drop(&mut self) {
        self.is_awaited.store(false, Ordering::Relaxed);
    }
}
