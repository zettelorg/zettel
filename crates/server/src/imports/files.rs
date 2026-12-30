//! Storing the files that pages need, out of the archive.

use std::collections::HashSet;
use std::convert::Infallible;
use std::io::{self, ErrorKind, Read, Seek, Write};

use bytes::{Bytes, BytesMut};
use futures_util::{Stream, stream};
use tokio::sync::mpsc;
use zettel_api::FileId;
use zettel_db::files::{CHUNK_BYTES, Incoming, PutError, Stored};
use zettel_db::imports::ImportJob;
use zettel_db::{DbError, in_time};
use zettel_import::{ArchiveError, ImportError};

use super::blocks::FileContent;
use super::pages::Drafted;
use super::run::{Halt, Worker};
use super::session::{Kept, Session};
use crate::files::Findings;

/// How many pieces wait to be stored while the next one is unpacked.
const AHEAD: usize = 2;

/// Cuts what is unpacked into pieces as they are stored, and looks at them.
struct Pieces {
    piece: BytesMut,
    findings: Findings,
    to: mpsc::Sender<Bytes>,
}

impl Pieces {
    fn send(&mut self) -> io::Result<()> {
        let piece = std::mem::take(&mut self.piece).freeze();
        self.findings.add(&piece);
        // Whoever stores them has given up.
        let sent = self.to.blocking_send(piece);
        sent.map_err(|gone| io::Error::new(ErrorKind::BrokenPipe, gone))
    }

    fn end(mut self) -> io::Result<Stored> {
        if !self.piece.is_empty() {
            self.send()?;
        }
        Ok(self.findings.stored())
    }
}

impl Write for Pieces {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = bytes.len().min(CHUNK_BYTES - self.piece.len());
        self.piece
            .extend_from_slice(bytes.get(..count).unwrap_or_default());
        if self.piece.len() == CHUNK_BYTES {
            self.send()?;
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn stream(pieces: mpsc::Receiver<Bytes>) -> impl Stream<Item = Result<Bytes, Infallible>> + Send {
    stream::unfold(pieces, |mut pieces| async move {
        let piece = pieces.recv().await?;
        Some((Ok(piece), pieces))
    })
}

/// Unpacks one file.
fn unpack<R: Read + Seek>(
    session: &mut Session<R>,
    content: &FileContent,
    to: mpsc::Sender<Bytes>,
) -> Result<Stored, ArchiveError> {
    let mut pieces = Pieces {
        piece: BytesMut::new(),
        findings: Findings::default(),
        to,
    };
    match content {
        FileContent::Entry(entry) => {
            session.export.copy_file(entry, &mut pieces)?;
        }
        FileContent::Embedded(bytes) => pieces.write_all(bytes).map_err(ArchiveError::Write)?,
    }
    pieces.end().map_err(ArchiveError::Write)
}

/// A file that is stored, and still belongs to no page.
#[derive(Debug)]
pub(super) struct Arrived {
    pub(super) id: FileId,
    pub(super) incoming: Incoming,
    pub(super) stored: Stored,
}

/// What came of the files of some pages.
#[derive(Debug, Default)]
pub(super) struct Arrivals {
    pub(super) arrived: Vec<Arrived>,
    /// Those that the archive has only a damaged copy of.
    pub(super) damaged: HashSet<FileId>,
}

/// An archive that can be read, but not this file.
pub(super) fn is_only_this_file(error: &ArchiveError) -> bool {
    match error {
        ArchiveError::Invalid { .. }
        | ArchiveError::Unsupported { .. }
        | ArchiveError::NotFound { .. }
        | ArchiveError::Encrypted { .. }
        | ArchiveError::Corrupt { .. } => true,
        ArchiveError::TooManyEntries { .. }
        | ArchiveError::NamesTooLong { .. }
        | ArchiveError::EntryTooLarge { .. }
        | ArchiveError::TotalTooLarge { .. }
        | ArchiveError::ExpansionTooHigh { .. }
        | ArchiveError::UnsafePath { .. }
        | ArchiveError::DuplicateEntry { .. }
        | ArchiveError::ReadTooMuch
        | ArchiveError::Read(_)
        | ArchiveError::Write(_) => false,
    }
}

/// Stores every file that these pages need. If this ends before the pages are there, the files go again.
pub(super) async fn store_files(
    worker: &Worker,
    job: &ImportJob,
    mut kept: Kept,
    drafted: &[Drafted],
) -> Result<(Kept, Arrivals), Halt> {
    let wanted = drafted.iter().flat_map(Drafted::files);
    let wanted: Vec<_> = wanted.collect();
    let sizes: Vec<u64> = wanted.iter().map(|file| kept.session.size(file)).collect();
    let room = in_time(worker.db.take_import_room(job, &sizes)).await?;
    let room = room.ok_or(Halt::Over)?;
    let mut arrivals = Arrivals::default();
    for (file, incoming) in wanted.into_iter().zip(room) {
        let (to, pieces) = mpsc::channel(AHEAD);
        let content = file.content.clone();
        let unpacked = worker.compute(kept, move |kept| unpack(&mut kept.session, &content, to));
        let blob = incoming.blob();
        let put = blob.store().put(blob, stream(pieces));
        let (unpacked, put) = tokio::join!(unpacked, put);
        let (back, unpacked) = unpacked?;
        kept = back;
        match put {
            Ok(()) => {}
            Err(PutError::Source(never)) => match never {},
            Err(PutError::Store(error)) => return Err(ended_by_others(error)),
        }
        let id = file.id;
        match unpacked {
            Ok(stored) => arrivals.arrived.push(Arrived {
                id,
                incoming,
                stored,
            }),
            Err(error) if is_only_this_file(&error) => {
                arrivals.damaged.insert(id);
            }
            Err(error) => return Err(ImportError::from(error).into()),
        }
    }
    Ok((kept, arrivals))
}

/// Whoever cancels an import drops the bytes that are on their way.
fn ended_by_others(error: DbError) -> Halt {
    match error {
        DbError::Refused(_) => Halt::Again,
        other @ (DbError::Unavailable(_)
        | DbError::OutcomeUnknown(_)
        | DbError::Constraint { .. }
        | DbError::Unmatched(_)
        | DbError::Internal(_)) => other.into(),
    }
}
