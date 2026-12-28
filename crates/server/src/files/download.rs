//! The bytes of a file on their way to somebody, which can take hours.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use futures_util::stream::{self, BoxStream, StreamExt as _};
use tokio::time::Instant;
use zettel_api::{FileId, PageId};
use zettel_db::files::{ByteRange, FileOnPage};
use zettel_db::public::Visitor;
use zettel_db::{Db, DbError, PageAccess};

use super::FileTurn;

/// How long somebody may go on reading after their access was taken away.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// Whoever downloads a file of a page.
#[derive(Debug)]
pub(crate) enum Reader {
    Member(PageAccess),
    /// By a public link that shows the page.
    Visitor(Visitor, PageId),
}

impl Reader {
    /// Fails if they may not read the file any more.
    async fn look_again(&self, db: &Db, file: FileId) -> Result<(), DbError> {
        match self {
            Self::Member(page) => db.is_still_readable(page, file).await,
            Self::Visitor(visitor, page) => db.visited_file(visitor, *page, file).await.map(drop),
        }
    }
}

/// A piece that is on its way to a visitor, with the turn that it is a part of.
struct Taken {
    bytes: bytes::Bytes,
    _turn: Arc<FileTurn>,
}

impl AsRef<[u8]> for Taken {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

/// A download that is under way.
pub(super) struct Download {
    db: Db,
    reader: Reader,
    file: FileId,
    bytes: BoxStream<'static, Result<bytes::Bytes, DbError>>,
    /// When the access was looked at the last time.
    looked: Instant,
    look_again: Duration,
    /// Until all of it was given out, or nobody wants it any more. A picture is taken at once, whether or not its
    /// reader is slow: it fits into what the connection keeps for them. For visitors the connection has it as well, until
    /// the last byte is written.
    turn: Arc<FileTurn>,
}

impl Download {
    /// For somebody who may read `file` now.
    pub(super) fn new(
        db: &Db,
        reader: Reader,
        file: &FileOnPage,
        range: ByteRange,
        turn: FileTurn,
    ) -> Self {
        Self {
            db: db.clone(),
            reader,
            file: file.id,
            bytes: file.blob.store().read(&file.blob, range),
            looked: Instant::now(),
            look_again: LOOK_AGAIN,
            turn: Arc::new(turn),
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
        // After it was read: a reader who paused gets nothing that was fetched for them before.
        if piece.is_some() && self.looked.elapsed() >= self.look_again {
            self.reader.look_again(&self.db, self.file).await?;
            self.looked = Instant::now();
        }
        Ok(match self.reader {
            Reader::Member(_) => piece,
            Reader::Visitor(..) => piece.map(|bytes| {
                bytes::Bytes::from_owner(Taken {
                    bytes,
                    _turn: Arc::clone(&self.turn),
                })
            }),
        })
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
