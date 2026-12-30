//! Taking in a request body of any size, a piece at a time. Whoever has a large body to read does it with
//! [`Chunks`]: such a route has no limit on time or size from outside.

use std::time::Duration;

use axum::body::{Body, BodyDataStream};
use axum::http::{HeaderMap, header};
use bytes::{Bytes, BytesMut};
use futures_util::{Stream, stream};
use zettel_db::files::{Announced, CHUNK_BYTES, PutError, Stored};

use super::speed::{Patience, Speed, Stopped, WINDOW};
use crate::app_error::{AppError, BODY};
use crate::cpu::{Cpu, CpuPanic, Lane};
use crate::files::Findings;

/// Three files at once are possible on a line of half a megabit, and nobody keeps a place for longer than one takes
/// at the least speed.
const PATIENCE: Patience = Patience {
    silence: Duration::from_secs(30),
    window: WINDOW,
};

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

impl From<Stopped> for BodyError {
    fn from(stopped: Stopped) -> Self {
        match stopped {
            Stopped::Broken(cause) => Self::Broken(cause),
            Stopped::TooSlow => Self::TooSlow,
        }
    }
}

impl From<BodyError> for AppError {
    fn from(error: BodyError) -> Self {
        match error {
            BodyError::Broken(_) | BodyError::WrongSize | BodyError::TooSlow => {
                Self::bad_request(BODY, error.to_string())
            }
            BodyError::Hash(panic) => Self::Internal(panic.into()),
        }
    }
}

impl From<PutError<AppError>> for AppError {
    fn from(error: PutError<AppError>) -> Self {
        match error {
            PutError::Source(error) => error,
            PutError::Store(error) => error.into(),
        }
    }
}

/// How large the body is, as the client says.
pub(crate) fn announced(headers: &HeaderMap) -> Result<u64, AppError> {
    let length = headers.get(header::CONTENT_LENGTH);
    let length = length.and_then(|length| length.to_str().ok()?.parse().ok());
    let message = "say with `Content-Length` how large the file is";
    length.ok_or_else(|| AppError::bad_request(header::CONTENT_LENGTH.as_str(), message))
}

/// A request body in pieces of [`CHUNK_BYTES`], but for the last one.
pub(crate) struct Chunks {
    body: BodyDataStream,
    /// What there is of the next piece.
    piece: BytesMut,
    /// What came with it and belongs to the one after.
    rest: Bytes,
    /// Whether the body has come to its end. Nobody may ask it for more then.
    is_over: bool,
    announced: Announced,
    size: u64,
    /// About all pieces so far. `None` while the next is looked at, and after that failed.
    findings: Option<Findings>,
    speed: Speed,
    cpu: Cpu,
}

impl Chunks {
    /// `announced` is how much there has to be, no more and no less, if anybody says so.
    pub(crate) fn new(body: Body, announced: impl Into<Announced>, cpu: Cpu) -> Self {
        Self {
            body: body.into_data_stream(),
            piece: BytesMut::new(),
            rest: Bytes::new(),
            is_over: false,
            announced: announced.into(),
            size: 0,
            findings: Some(Findings::default()),
            speed: Speed::new(PATIENCE),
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
        let is_whole = match self.announced {
            Announced::Bytes(bytes) => self.size == bytes,
            Announced::Unknown => self.is_over && self.piece.is_empty() && self.rest.is_empty(),
        };
        let findings = self.findings.filter(|_| is_whole);
        Ok(findings.ok_or(BodyError::WrongSize)?.stored())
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

    /// The next part of the body as it came, or `None` at its end, however often that is asked.
    async fn more(&mut self) -> Result<Option<Bytes>, BodyError> {
        if self.is_over {
            return Ok(None);
        }
        let more = self.speed.next(&mut self.body).await?;
        self.is_over = more.is_none();
        Ok(more)
    }

    /// Waits until the next piece is whole. What there is of it stays when this is given up. Where nobody has said how
    /// much comes, the last one is what there is at the end.
    async fn fill(&mut self) -> Result<(), BodyError> {
        let wanted = match self.announced {
            Announced::Bytes(bytes) => {
                let missing = usize::try_from(bytes - self.size);
                missing.map_or(CHUNK_BYTES, |size| size.min(CHUNK_BYTES))
            }
            Announced::Unknown => CHUNK_BYTES,
        };
        self.piece.reserve(wanted - self.piece.len());
        while self.piece.len() < wanted {
            if self.rest.is_empty() {
                self.rest = match (self.more().await?, self.announced) {
                    (Some(more), _) => more,
                    (None, Announced::Unknown) => return Ok(()),
                    (None, Announced::Bytes(_)) => return Err(BodyError::WrongSize),
                };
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
        let (piece, findings) = (piece.freeze(), self.findings.take());
        let mut findings = findings.ok_or(BodyError::WrongSize)?;
        let looked_at = self.cpu.run(Lane::Interactive, move || {
            findings.add(&piece);
            (piece, findings)
        });
        let (piece, findings) = looked_at.await?;
        self.findings = Some(findings);
        Ok(Some(piece))
    }

    /// There must be nothing after what was announced.
    async fn end(&mut self) -> Result<Option<Bytes>, BodyError> {
        while self.rest.is_empty() {
            let Some(more) = self.more().await? else {
                return Ok(None);
            };
            self.rest = more;
        }
        Err(BodyError::WrongSize)
    }
}

#[cfg(test)]
#[path = "stream_body_tests.rs"]
mod tests;
