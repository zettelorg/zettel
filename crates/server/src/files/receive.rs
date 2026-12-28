//! Taking in bytes that somebody sends, whatever they are for.

use std::time::Duration;

use axum::body::Body;
use tokio_util::sync::CancellationToken;
use zettel_api::{ApiErrorCode, UserId};
use zettel_db::DbError;
use zettel_db::files::{BlobRef, Stored};

use crate::AppState;
use crate::app_error::AppError;
use crate::http::Chunks;

/// How long an upload may go on once the server is told to stop. The connection is cut off soon after that.
const LAST_MOMENT: Duration = Duration::from_secs(4);

/// Waits for a turn of `user`, then for `begin`, which takes room for `size` bytes, and then for all of them.
/// They are stored in the `blob` of what has begun, and whatever happens on the way, they go when that is
/// dropped.
pub(crate) async fn receive<Begun>(
    state: &AppState,
    user: UserId,
    (size, bytes): (u64, Body),
    begin: impl AsyncFnOnce() -> Result<Begun, DbError>,
    blob: fn(&Begun) -> &BlobRef,
) -> Result<(Begun, Stored), AppError> {
    let received = async {
        let mut chunks = Chunks::new(bytes, size, state.cpu().clone());
        let _turn = tokio::select! {
            // Whether there is room comes before what is wrong with the file.
            biased;
            turn = state.files().upload(user) => turn?,
            // Whoever has gone away waits for nothing.
            gone = chunks.breaks_off() => return Err(gone.into()),
        };
        let begun = begin().await?;
        let to = blob(&begun);
        to.store().put(to, chunks.pieces()).await?;
        Ok((begun, chunks.stored()?))
    };
    tokio::select! {
        received = received => received,
        () = too_late(state.shutdown()) => {
            let message = "the server is stopping, send the file again in a moment";
            Err(AppError::refused(ApiErrorCode::Unavailable, message))
        }
    }
}

/// Ends a while after the server was told to stop, when there is still time to clean up and to answer.
async fn too_late(stopping: &CancellationToken) {
    stopping.cancelled().await;
    tokio::time::sleep(LAST_MOMENT).await;
}
