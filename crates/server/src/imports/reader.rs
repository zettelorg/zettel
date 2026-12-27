//! The archive of an import as something to read from and to jump about in, which is what a ZIP needs.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::anyhow;
use bytes::Bytes;
use futures_util::StreamExt as _;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use zettel_db::DbError;
use zettel_db::files::{BlobRef, ByteRange, CHUNK_BYTES};

const CHUNK: u64 = CHUNK_BYTES as u64;

/// How many chunks are kept: 2 MiB. The parser reads a few places at once, such as the list of the files and
/// one of them.
const KEPT: usize = 8;

/// Why the archive could not be read any more.
#[derive(Debug)]
pub(super) enum Broken {
    /// The server is about to stop.
    Stopping,
    Database(DbError),
}

/// What has gone wrong with an [`ArchiveReader`], for whoever gave it away. Whatever was made of what it had
/// read must not be used then: the parser takes some errors for damage in the archive.
#[derive(Debug, Clone, Default)]
pub(super) struct Trouble(Arc<Mutex<Option<Broken>>>);

impl Trouble {
    pub(super) fn take(&self) -> Option<Broken> {
        let mut broken = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        broken.take()
    }

    fn set(&self, broken: Broken) -> io::Error {
        let mut found = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // The first one is the reason for the others.
        found.get_or_insert(broken);
        // Not one of those that say that the bytes are bad.
        ErrorKind::ConnectionAborted.into()
    }
}

/// Reads an archive a chunk at a time, each with a query of its own: no connection is held in between.
///
/// It waits for the database on the thread that it is on, so use it where [`Cpu`](crate::Cpu) runs work.
#[derive(Debug)]
pub(super) struct ArchiveReader {
    archive: BlobRef,
    size: u64,
    at: u64,
    /// By their number, the last used at the end.
    chunks: VecDeque<(u64, Bytes)>,
    runtime: Handle,
    stop: CancellationToken,
    trouble: Trouble,
}

impl ArchiveReader {
    /// Call it inside of the runtime.
    pub(super) fn new(archive: BlobRef, size: u64, stop: CancellationToken) -> (Self, Trouble) {
        let trouble = Trouble::default();
        let reader = Self {
            archive,
            size,
            at: 0,
            chunks: VecDeque::with_capacity(KEPT),
            runtime: Handle::current(),
            stop,
            trouble: trouble.clone(),
        };
        (reader, trouble)
    }

    fn chunk(&mut self, number: u64) -> io::Result<Bytes> {
        let known = self.chunks.iter().position(|(known, _)| *known == number);
        if let Some(chunk) = known.and_then(|known| self.chunks.remove(known)) {
            let bytes = chunk.1.clone();
            self.chunks.push_back(chunk);
            return Ok(bytes);
        }
        let start = number * CHUNK;
        let range = ByteRange {
            start,
            end: self.size.min(start + CHUNK),
        };
        let fetched = self.runtime.block_on(async {
            let mut chunk = self.archive.store().read(&self.archive, range);
            self.stop.run_until_cancelled(chunk.next()).await
        });
        let bytes = match fetched {
            Some(Some(Ok(bytes))) => bytes,
            Some(Some(Err(error))) => return Err(self.trouble.set(Broken::Database(error))),
            Some(None) => {
                let error = DbError::Internal(anyhow!("a chunk of an archive is not there"));
                return Err(self.trouble.set(Broken::Database(error)));
            }
            None => return Err(self.trouble.set(Broken::Stopping)),
        };
        if self.chunks.len() == KEPT {
            self.chunks.pop_front();
        }
        self.chunks.push_back((number, bytes.clone()));
        Ok(bytes)
    }
}

impl Read for ArchiveReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.size || buffer.is_empty() {
            return Ok(0);
        }
        let chunk = self.chunk(self.at / CHUNK)?;
        let from = usize::try_from(self.at % CHUNK).unwrap_or(CHUNK_BYTES);
        let rest = chunk.get(from..).unwrap_or_default();
        let count = rest.len().min(buffer.len());
        for (to, from) in buffer.iter_mut().zip(rest) {
            *to = *from;
        }
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for ArchiveReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
