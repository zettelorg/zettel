//! Taking in a request body of any size, a piece at a time. Whoever has a large body to read does it with
//! [`Chunks`]: such a route has no limit on time or size from outside.

use std::time::Duration;

use axum::body::{Body, BodyDataStream};
use axum::http::{HeaderMap, header};
use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt as _, stream};
use sha2::{Digest as _, Sha256};
use tokio::time::{Instant, timeout};
use zettel_db::files::{CHUNK_BYTES, DEAD_AFTER, PutError, Sha256Hash, Stored};
use zettel_doc::media::{MediaType, sniff};

use crate::app_error::AppError;
use crate::cpu::{Cpu, CpuPanic, Lane};

/// How long nothing may come.
const SILENCE: Duration = Duration::from_secs(30);

/// How often it is looked at how much has come.
const WINDOW: Duration = Duration::from_secs(60);

/// What has to come in that time: 16 KiB a second. Somebody slower would hold their place for hours.
const PER_WINDOW: u64 = 60 * 16 * 1024;

/// How long all of it may be waited for: ten minutes, and what it takes at 64 KiB a second. Otherwise a few that send as
/// slowly as they may would hold the places of all others for days.
fn time_for(size: u64) -> Duration {
    Duration::from_secs(10 * 60 + size / (64 * 1024))
}
/// The largest file that a server can be set to take. The clean-up takes what is older for dead.
const _: () = assert!(10 * 60 + u32::MAX as u64 / (64 * 1024) < DEAD_AFTER.as_secs());

/// Why a body did not come in as it should.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BodyError {
    #[error("the file stopped coming in the middle")]
    Broken(#[source] axum::Error),
    #[error("the file has another size than `Content-Length` says")]
    WrongSize,
    #[error("the file came too slowly")]
    TooSlow,
    #[error(transparent)]
    Hash(#[from] CpuPanic),
}

impl From<BodyError> for AppError {
    fn from(error: BodyError) -> Self {
        match error {
            BodyError::Broken(_) | BodyError::WrongSize | BodyError::TooSlow => {
                Self::bad_request(error.to_string())
            }
            BodyError::Hash(panic) => Self::Internal(panic.into()),
        }
    }
}

impl From<PutError<BodyError>> for AppError {
    fn from(error: PutError<BodyError>) -> Self {
        match error {
            PutError::Source(error) => error.into(),
            PutError::Store(error) => error.into(),
        }
    }
}

/// How large the body is, as the client says.
pub(crate) fn announced(headers: &HeaderMap) -> Result<u64, AppError> {
    let length = headers.get(header::CONTENT_LENGTH);
    let length = length.and_then(|length| length.to_str().ok()?.parse().ok());
    length.ok_or_else(|| AppError::bad_request("say with `Content-Length` how large the file is"))
}

/// Whether bytes come fast enough. Only the time counts for which the server waits for them, and not what it
/// takes itself to store them.
#[derive(Debug)]
struct Pace {
    /// How much longer it may be waited for.
    left: Duration,
    waited: Duration,
    came: u64,
}

impl Pace {
    fn new(size: u64) -> Self {
        Self {
            left: time_for(size),
            waited: Duration::ZERO,
            came: 0,
        }
    }

    fn note(&mut self, waited: Duration, bytes: usize) -> Result<(), BodyError> {
        self.waited += waited;
        self.came += bytes as u64;
        self.left = self.left.checked_sub(waited).ok_or(BodyError::TooSlow)?;
        if self.waited >= WINDOW {
            if self.came < PER_WINDOW {
                return Err(BodyError::TooSlow);
            }
            (self.waited, self.came) = (Duration::ZERO, 0);
        }
        Ok(())
    }
}

/// A request body in pieces of [`CHUNK_BYTES`], but for the last one.
pub(crate) struct Chunks {
    body: BodyDataStream,
    /// What there is of the next piece.
    piece: BytesMut,
    /// What came with it and belongs to the one after.
    rest: Bytes,
    announced: u64,
    size: u64,
    /// Of the first piece. A file without one is unknown.
    media: Option<MediaType>,
    /// Of all pieces so far. `None` while it is worked out, and after that failed.
    hash: Option<Sha256>,
    pace: Pace,
    cpu: Cpu,
}

impl Chunks {
    /// `announced` is how much there has to be, no more and no less.
    pub(crate) fn new(body: Body, announced: u64, cpu: Cpu) -> Self {
        Self {
            body: body.into_data_stream(),
            piece: BytesMut::new(),
            rest: Bytes::new(),
            announced,
            size: 0,
            media: None,
            hash: Some(Sha256::new()),
            pace: Pace::new(announced),
            cpu,
        }
    }

    /// The pieces, each of which is hashed when it is given. Whoever stores one while they ask for the next
    /// waits for the slower of the two only.
    pub(crate) fn pieces(&mut self) -> impl Stream<Item = Result<Bytes, BodyError>> + Send {
        stream::try_unfold(self, |chunks| async move {
            let piece = chunks.next().await?;
            Ok(piece.map(|piece| (piece, chunks)))
        })
    }

    /// What was found out, once all the pieces were taken.
    pub(crate) fn stored(self) -> Result<Stored, BodyError> {
        let hash = self.hash.filter(|_| self.size == self.announced);
        let hash = hash.ok_or(BodyError::WrongSize)?;
        Ok(Stored {
            size: self.size,
            sha256: Sha256Hash(hash.finalize().into()),
            media: self.media.unwrap_or(MediaType::Unknown),
        })
    }

    /// Takes in the first piece, and ends only when there will be no more of it. For whoever has to wait before
    /// they can take the pieces: nobody else would notice that the sender is gone. It can be given up at any
    /// time, and nothing is lost.
    pub(crate) async fn breaks_off(&mut self) -> BodyError {
        match self.fill().await {
            Ok(()) => std::future::pending().await,
            Err(error) => error,
        }
    }

    /// Waits until the next piece is whole. What there is of it stays when this is given up.
    async fn fill(&mut self) -> Result<(), BodyError> {
        let missing = self.announced - self.size;
        let wanted = usize::try_from(missing).map_or(CHUNK_BYTES, |size| size.min(CHUNK_BYTES));
        self.piece.reserve(wanted - self.piece.len());
        while self.piece.len() < wanted {
            if self.rest.is_empty() {
                self.rest = self.receive().await?.ok_or(BodyError::WrongSize)?;
            }
            let fits = self.rest.len().min(wanted - self.piece.len());
            self.piece.extend_from_slice(&self.rest.split_to(fits));
        }
        Ok(())
    }

    async fn next(&mut self) -> Result<Option<Bytes>, BodyError> {
        self.fill().await?;
        let piece = std::mem::take(&mut self.piece);
        if piece.is_empty() {
            return self.end().await;
        }
        self.size += piece.len() as u64;
        self.media.get_or_insert_with(|| sniff(&piece));
        let (piece, hash) = (piece.freeze(), self.hash.take());
        let mut hash = hash.ok_or(BodyError::WrongSize)?;
        let hashed = self.cpu.run(Lane::Interactive, move || {
            hash.update(&piece);
            (piece, hash)
        });
        let (piece, hash) = hashed.await?;
        self.hash = Some(hash);
        Ok(Some(piece))
    }

    /// There must be nothing after what was announced.
    async fn end(&mut self) -> Result<Option<Bytes>, BodyError> {
        while self.rest.is_empty() {
            let Some(more) = self.receive().await? else {
                return Ok(None);
            };
            self.rest = more;
        }
        Err(BodyError::WrongSize)
    }

    /// Whatever comes next.
    async fn receive(&mut self) -> Result<Option<Bytes>, BodyError> {
        let asked = Instant::now();
        let Ok(received) = timeout(SILENCE, self.body.next()).await else {
            return Err(BodyError::TooSlow);
        };
        let received = received.transpose().map_err(BodyError::Broken)?;
        let bytes = received.as_ref().map_or(0, Bytes::len);
        self.pace.note(asked.elapsed(), bytes)?;
        Ok(received)
    }
}

#[cfg(test)]
#[path = "stream_body_tests.rs"]
mod tests;
