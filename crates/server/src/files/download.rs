//! The bytes of a file on their way to somebody, which can take hours.

use std::time::Duration;

use axum::body::Body;
use futures_util::stream::{self, BoxStream, StreamExt as _};
use tokio::time::Instant;
use zettel_api::FileId;
use zettel_db::files::{ByteRange, FileOnPage};
use zettel_db::{Db, DbError, PageAccess};

use super::FileTurn;

/// How long somebody may go on reading after their access was taken away.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// A download that is under way.
pub(super) struct Download {
    db: Db,
    page: PageAccess,
    file: FileId,
    bytes: BoxStream<'static, Result<bytes::Bytes, DbError>>,
    /// When the access was looked at the last time.
    looked: Instant,
    look_again: Duration,
    /// How many bytes are not read from the database yet.
    left: u64,
    /// Until those are read, or nobody wants them any more. A picture is read at once, so whoever receives a page
    /// full of them slowly holds up nobody.
    turn: Option<FileTurn>,
}

impl Download {
    /// For somebody who may read `file` on `page` now.
    pub(super) fn new(
        db: &Db,
        page: PageAccess,
        file: &FileOnPage,
        range: ByteRange,
        turn: FileTurn,
    ) -> Self {
        Self {
            db: db.clone(),
            page,
            file: file.id,
            bytes: file.blob.store().read(&file.blob, range),
            looked: Instant::now(),
            look_again: LOOK_AGAIN,
            left: range.end - range.start,
            turn: Some(turn),
        }
    }

    /// An error ends the connection, so that nobody takes what they have for the whole file.
    pub(super) fn body(self) -> Body {
        Body::from_stream(stream::try_unfold(self, |mut download| async move {
            let piece = download.next().await?;
            Ok::<_, DbError>(piece.map(|piece| (piece, download)))
        }))
    }

    async fn next(&mut self) -> Result<Option<bytes::Bytes>, DbError> {
        let piece = self.bytes.next().await.transpose()?;
        let read = piece.as_ref().map_or(0, bytes::Bytes::len) as u64;
        self.left = self.left.saturating_sub(read);
        if self.left == 0 {
            self.turn = None;
        }
        // After it was read: a reader who paused gets nothing that was fetched for them before.
        if piece.is_some() && self.looked.elapsed() >= self.look_again {
            self.db.is_still_readable(&self.page, self.file).await?;
            self.looked = Instant::now();
        }
        Ok(piece)
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
