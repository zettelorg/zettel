//! Taking in bytes that somebody sends, whatever they are for.

use std::pin::Pin;
use std::time::Duration;

use axum::body::Body;
use bytes::Bytes;
use futures_util::{Stream, TryStreamExt as _};
use tokio_util::sync::CancellationToken;
use zettel_api::{ApiErrorCode, UserId};
use zettel_db::DbError;
use zettel_db::files::{Announced, BlobRef, Stored, Upload};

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

impl<To: Sync> Arriving for Upload<To> {
    fn blob(&self) -> &BlobRef {
        Self::blob(self)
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
    let received = Box::pin(async {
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
    });
    until_too_late(state, received).await
}

/// The same for bytes that need no turn here: those of another server, for which whoever calls this has one of another kind,
/// and those that are in memory already. Another server may not say how many come, so room is taken on the way.
pub(super) async fn receive_at_once<To: Send + Sync>(
    state: &AppState,
    (announced, bytes): (Announced, Body),
    begin: impl Future<Output = Result<Upload<To>, DbError>>,
) -> Result<(Upload<To>, Stored), AppError> {
    let received = Box::pin(async {
        let mut chunks = Chunks::new(bytes, announced, state.cpu().clone());
        let begun = begin.await?;
        let to = begun.blob();
        let pieces = with_room(chunks.pieces().map_err(AppError::from), &begun);
        to.store().put(to, pieces).await?;
        Ok((begun, chunks.stored()?))
    });
    until_too_late(state, received).await
}

/// Ends it with a refusal when the server is about to be gone.
///
/// What takes the bytes in is on the heap. It is the largest part of a request that brings files, and each `async fn` that is given
/// a future has room for it twice: a few of those within each other are more than the stack of a thread has.
async fn until_too_late<T>(
    state: &AppState,
    received: Pin<Box<impl Future<Output = Result<T, AppError>>>>,
) -> Result<T, AppError> {
    tokio::select! {
        received = received => received,
        () = too_late(state.shutdown()) => Err(stopping()),
    }
}

/// Each piece once there is room for it.
fn with_room<To: Sync>(
    pieces: impl Stream<Item = Result<Bytes, AppError>> + Send,
    begun: &Upload<To>,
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
