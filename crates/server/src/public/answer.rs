//! The answers to visitors, for as long as they are here.
//!
//! What makes a page takes a place and memory, and gives both back when it is made. But the answer stays here until
//! whoever asked has taken it, which they may never do. So it moves from the one account to the other: before the work
//! gives its place back, the answer has room among those that are on their way, and it keeps that room until the last
//! byte is written or the visitor is gone. Somebody who has no room left there is refused, and nothing waits: whoever
//! waits would keep a place from others meanwhile.

use std::convert::Infallible;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse as _, Response};
use futures_util::stream;
use serde::Serialize;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::app_error::AppError;
use crate::http::Network;
use crate::http::turns::{COME_BACK, Lanes};
use crate::memory::Memory;

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// What is counted. An answer takes at least one, whatever its size, because the connection takes some as well.
const UNIT: usize = 64 * KIB;

/// How many visitors at different addresses can have all that one may have.
const SHARES: usize = 4;

/// The room for answers that are on their way. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Unread {
    all: Arc<Semaphore>,
    units: usize,
    by_network: Lanes<Network>,
}

/// An answer with the room that it takes. It is gone when nobody has a piece of it any more.
struct Kept {
    json: Vec<u8>,
    _of_all: OwnedSemaphorePermit,
    _own: OwnedSemaphorePermit,
}

impl AsRef<[u8]> for Kept {
    fn as_ref(&self) -> &[u8] {
        &self.json
    }
}

impl Unread {
    /// A sixteenth of what the process may use.
    pub(crate) fn with(memory: Memory) -> Self {
        let units = (memory.bytes() / 16).clamp(16 * MIB, 128 * MIB) / UNIT;
        Self {
            all: Arc::new(Semaphore::new(units)),
            units,
            by_network: Lanes::default(),
        }
    }

    /// Makes the answer to somebody at `network`. Whoever calls it gives back what the work has taken when this has
    /// returned, and not before.
    ///
    /// # Errors
    ///
    /// `rate_limited` if they have too much already that they have not taken, or all visitors together.
    pub(super) fn answer(
        &self,
        network: Network,
        answer: &impl Serialize,
    ) -> Result<Response, AppError> {
        let mut json =
            serde_json::to_vec(answer).map_err(|error| AppError::Internal(error.into()))?;
        json.shrink_to_fit();
        // One that is larger than all that somebody may have goes alone.
        let share = self.units / SHARES;
        let units = json.len().div_ceil(UNIT).clamp(1, share);
        let units = u32::try_from(units).map_err(|error| AppError::Internal(error.into()))?;
        let take = |room: Arc<Semaphore>| {
            let taken = room.try_acquire_many_owned(units);
            taken.map_err(|_full| AppError::RateLimited { wait: COME_BACK })
        };
        let own = take(self.by_network.lane(network, share))?;
        let kept = Bytes::from_owner(Kept {
            json,
            _of_all: take(Arc::clone(&self.all))?,
            _own: own,
        });
        Ok(respond(kept))
    }
}

/// In pieces, so that something that makes others of them, such as a compression, does so while it is taken and not all
/// at once. Each piece keeps the whole.
fn respond(kept: Bytes) -> Response {
    let length = HeaderValue::from(kept.len());
    let pieces = stream::unfold(kept, |mut rest| async move {
        let size = rest.len().min(UNIT);
        let piece = (size > 0).then(|| rest.split_to(size))?;
        Some((Ok::<_, Infallible>(piece), rest))
    });
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        ),
        (header::CONTENT_LENGTH, length),
    ];
    (headers, Body::from_stream(pieces)).into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    fn network(last: u8) -> Network {
        Network::nearest(Some([192, 0, 2, last].into()))
    }

    #[tokio::test]
    async fn an_answer_has_its_room_until_it_is_taken() {
        let unread = Unread::with(Memory::from_mib(256));
        let long = "a".repeat(3 * MIB);
        let mut kept = Vec::new();
        while let Ok(answer) = unread.answer(network(1), &long) {
            kept.push(answer);
        }
        assert_eq!(kept.len(), 1, "4 MiB are for one address");
        assert!(unread.answer(network(2), &long).is_ok());

        let answer = kept.pop().unwrap();
        assert_eq!(
            answer.headers()[header::CONTENT_LENGTH],
            (3 * MIB + 2).to_string()
        );
        let taken = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        assert_eq!(serde_json::from_slice::<String>(&taken).unwrap(), long);
        assert!(unread.answer(network(1), &long).is_ok());
    }

    /// The bytes that hyper has taken from the body, and not written yet, are still there.
    #[tokio::test]
    async fn a_piece_keeps_the_room_of_the_whole() {
        use futures_util::StreamExt as _;

        let unread = Unread::with(Memory::from_mib(256));
        let larger = "a".repeat(9 * MIB);
        let mut pieces = unread
            .answer(network(1), &larger)
            .unwrap()
            .into_body()
            .into_data_stream();
        let piece = pieces.next().await.unwrap().unwrap();
        drop(pieces);
        assert!(unread.answer(network(1), &"small").is_err());
        drop(piece);
        assert_eq!(unread.all.available_permits(), unread.units);
        assert!(unread.answer(network(1), &larger).is_ok(), "it goes alone");
    }
}
