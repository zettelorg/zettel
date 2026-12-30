//! Taking in bytes that somebody sends, whatever they are for.

use std::time::Duration;

use axum::body::Body;
use bytes::Bytes;
use futures_util::{Stream, TryStreamExt as _};
use tokio_util::sync::CancellationToken;
use zettel_api::{ApiErrorCode, UserId};
use zettel_db::DbError;
use zettel_db::files::{Announced, BlobRef, ComesAhead, Stored, Upload};

use crate::AppState;
use crate::app_error::AppError;
use crate::http::Chunks;

/// How long an upload may go on once the server is told to stop. The connection is cut off soon after that.
const LAST_MOMENT: Duration = Duration::from_secs(4);

/// What has room for bytes that are on their way.
pub(crate) trait Arriving: Sync {
    /// Where they go.
    fn blob(&self) -> &BlobRef;
}

impl Arriving for Upload {
    fn blob(&self) -> &BlobRef {
        Self::blob(self)
    }
}

impl Arriving for ComesAhead {
    fn blob(&self) -> &BlobRef {
        Self::blob(self)
    }
}

/// The same for bytes of which nobody may have said how many come.
pub(super) trait Growing: Arriving {
    /// Sees to it that there is room for so many bytes in all.
    fn make_room(&self, bytes: u64) -> impl Future<Output = Result<(), DbError>> + Send;
}

impl Growing for Upload {
    async fn make_room(&self, bytes: u64) -> Result<(), DbError> {
        Self::make_room(self, bytes).await
    }
}

impl Growing for ComesAhead {
    async fn make_room(&self, bytes: u64) -> Result<(), DbError> {
        Self::make_room(self, bytes).await
    }
}

/// Waits for a turn of `user`, then for `begin`, which takes room for all of the `size` that is announced, and then for all
/// bytes. They are stored in what has begun, and whatever happens on the way, they go when that is dropped.
pub(crate) async fn receive<Begun: Arriving>(
    state: &AppState,
    user: UserId,
    (size, bytes): (u64, Body),
    begin: impl Future<Output = Result<Begun, DbError>>,
) -> Result<(Begun, Stored), AppError> {
    until_too_late(state, async {
        let mut chunks = Chunks::new(bytes, size, state.cpu().clone());
        let _turn = tokio::select! {
            // Whether there is room comes before what is wrong with the file.
            biased;
            turn = state.files().upload(user) => turn?,
            // Whoever has gone away waits for nothing.
            gone = chunks.breaks_off() => return Err(gone.into()),
        };
        let begun = begin.await?;
        let to = begun.blob();
        let pieces = chunks.pieces().map_err(AppError::from);
        to.store().put(to, pieces).await?;
        Ok((begun, chunks.stored()?))
    })
    .await
}

/// The same for the bytes of another server, which may not say how many come. Only what is [`Growing`] can take more room on
/// the way. Whoever calls this has a turn already: the other server does not wait for one.
pub(super) async fn receive_fetched<Begun: Growing>(
    state: &AppState,
    (announced, bytes): (Announced, Body),
    begin: impl Future<Output = Result<Begun, DbError>>,
) -> Result<(Begun, Stored), AppError> {
    until_too_late(state, async {
        let mut chunks = Chunks::new(bytes, announced, state.cpu().clone());
        let begun = begin.await?;
        let to = begun.blob();
        let pieces = with_room(chunks.pieces().map_err(AppError::from), &begun);
        to.store().put(to, pieces).await?;
        Ok((begun, chunks.stored()?))
    })
    .await
}

/// Ends it with a refusal when the server is about to be gone.
async fn until_too_late<T>(
    state: &AppState,
    received: impl Future<Output = Result<T, AppError>>,
) -> Result<T, AppError> {
    tokio::select! {
        received = received => received,
        () = too_late(state.shutdown()) => Err(stopping()),
    }
}

/// Each piece once there is room for it.
fn with_room(
    pieces: impl Stream<Item = Result<Bytes, AppError>> + Send,
    begun: &impl Growing,
) -> impl Stream<Item = Result<Bytes, AppError>> + Send {
    let mut size = 0;
    pieces.and_then(move |piece| {
        size += piece.len() as u64;
        async move {
            begun.make_room(size).await?;
            Ok(piece)
        }
    })
}

/// What to say when a file cannot come any more.
pub(super) fn stopping() -> AppError {
    let message = "the server is stopping, send the file again in a moment";
    AppError::refused(ApiErrorCode::Unavailable, message)
}

/// Ends a while after the server was told to stop, when there is still time to clean up and to answer.
async fn too_late(stopping: &CancellationToken) {
    stopping.cancelled().await;
    tokio::time::sleep(LAST_MOMENT).await;
}
