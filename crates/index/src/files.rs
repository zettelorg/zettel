//! The files of an index. Nothing that Tantivy reads is taken for what was written before it was checked,
//! part by part, whether for a search or for joining files.
//!
//! They are read, not mapped into memory: the system ends a program that reads a mapped file behind its
//! end, or from a disk that fails.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sha2::{Digest as _, Sha256};
use tantivy::directory::error::{DeleteError, LockError, OpenReadError, OpenWriteError};
use tantivy::directory::{
    DirectoryLock, FileHandle, Lock, MmapDirectory, OwnedBytes, RamDirectory, WatchCallback,
    WatchHandle, WritePtr,
};
use tantivy::{Directory, HasLen};

use crate::broken::{Broken, Cause};
use crate::cache::{CACHE, LARGEST};
use crate::seal::{NotWhole, PART, Parts, Seal, Sealing};

/// The list of the files that an index is made of, as of its last commit.
pub(crate) const META: &str = "meta.json";
/// The length of the checksum of a list.
const LIST_CHECKSUM: usize = 32;

/// A folder, or the same in memory. Its clones are one.
#[derive(Debug, Clone)]
pub(crate) struct Files {
    /// For everything but reading.
    inner: Box<dyn Directory>,
    folder: Option<PathBuf>,
    shared: Arc<Shared>,
}

#[derive(Debug, Default)]
struct Shared {
    /// Every file that is complete, with its seal.
    seals: Mutex<BTreeMap<String, Seal>>,
    /// Set for ever once anything was not as it was written.
    is_damaged: AtomicBool,
}

impl Files {
    pub(crate) fn open(folder: &Path) -> tantivy::Result<Self> {
        Ok(Self {
            inner: Box::new(MmapDirectory::open(folder)?),
            folder: Some(folder.to_owned()),
            shared: Arc::default(),
        })
    }

    /// With another way to write. It has to write to `folder` all the same.
    #[cfg(test)]
    pub(crate) fn written_by(self, inner: Box<dyn Directory>) -> Self {
        Self { inner, ..self }
    }

    pub(crate) fn in_memory() -> Self {
        Self {
            inner: Box::new(RamDirectory::create()),
            folder: None,
            shared: Arc::default(),
        }
    }

    /// Fails if anything that was read so far was not what had been written. That includes what Tantivy read
    /// in threads of its own, where nobody hears of a failure.
    pub(crate) fn whole(&self) -> Result<(), Broken> {
        if self.shared.is_damaged.load(Ordering::Acquire) {
            Err(Broken::Damaged(Cause::File))
        } else {
            Ok(())
        }
    }

    fn seals(&self) -> MutexGuard<'_, BTreeMap<String, Seal>> {
        let seals = self.shared.seals.lock();
        seals.unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads all of a file, and fails if it is not the one that was there at the last commit.
    pub(crate) fn check(&self, name: &str) -> io::Result<()> {
        let wanted = self.seals().get(name).copied();
        let file = self.file(name)?;
        if wanted != Some(file.parts.seal) {
            return self.damaged(Err(NotWhole::OtherFile.into()));
        }
        for start in (0..file.parts.length).step_by(LARGEST) {
            file.read(start..file.parts.length.min(start + LARGEST))?;
        }
        Ok(())
    }

    /// Removes what an interrupted program left behind. Only the one that writes may do that.
    pub(crate) fn tidy(&self) -> io::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with(".tmp") {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn file(&self, name: &str) -> io::Result<Sealed> {
        static OPENED: AtomicU64 = AtomicU64::new(0);
        let source = match &self.folder {
            Some(folder) => Source::Disk(File::open(folder.join(name))?),
            None => {
                let file = self.inner.get_file_handle(Path::new(name));
                Source::Memory(file.map_err(io::Error::other)?)
            }
        };
        let read = |range| source.read(range);
        let parts = self.damaged(Parts::read(name, source.size()?, read))?;
        Ok(Sealed {
            source,
            parts,
            number: OPENED.fetch_add(1, Ordering::Relaxed),
            shared: Arc::clone(&self.shared),
        })
    }

    fn damaged<T>(&self, read: io::Result<T>) -> io::Result<T> {
        self.shared.noted(read)
    }
}

impl Shared {
    /// Remembers a failure that says that a file is not what was written.
    fn noted<T>(&self, read: io::Result<T>) -> io::Result<T> {
        if let Err(error) = &read
            && error.kind() != io::ErrorKind::NotFound
        {
            self.is_damaged.store(true, Ordering::Release);
        }
        read
    }
}

/// A file that is read in parts, each of which is checked.
struct Sealed {
    source: Source,
    parts: Parts,
    /// No other file that was ever opened has it.
    number: u64,
    shared: Arc<Shared>,
}

enum Source {
    Disk(File),
    /// Nothing damages it there, so it is not checked again.
    Memory(Arc<dyn FileHandle>),
}

impl Source {
    fn size(&self) -> io::Result<usize> {
        match self {
            Self::Disk(file) => usize::try_from(file.metadata()?.len()).map_err(io::Error::other),
            Self::Memory(file) => Ok(file.len()),
        }
    }

    fn read(&self, range: Range<usize>) -> io::Result<Vec<u8>> {
        match self {
            Self::Disk(file) => {
                let mut bytes = vec![0; range.len()];
                let start = u64::try_from(range.start).map_err(io::Error::other)?;
                file.read_exact_at(&mut bytes, start)?;
                Ok(bytes)
            }
            Self::Memory(file) => Ok(file.read_bytes(range)?.to_vec()),
        }
    }
}

impl Sealed {
    fn read(&self, range: Range<usize>) -> io::Result<OwnedBytes> {
        if range.is_empty() {
            return Ok(OwnedBytes::empty());
        }
        if range.end > self.parts.length {
            return self.shared.noted(Err(NotWhole::End.into()));
        }
        if let Source::Memory(file) = &self.source {
            return file.read_bytes(range);
        }
        let (first, end) = (range.start / PART, range.end.div_ceil(PART));
        let start = first * PART;
        let piece = self.piece(first, end)?;
        Ok(OwnedBytes::new(piece).slice(range.start - start..range.end - start))
    }

    /// The parts from `first` to before `end`.
    fn piece(&self, first: usize, end: usize) -> io::Result<Arc<[u8]>> {
        let key = (self.number, first, end - first);
        if let Some(piece) = CACHE.get(key) {
            return Ok(piece);
        }
        let range = first * PART..self.parts.length.min(end * PART);
        let read = self.source.read(range).and_then(|bytes| {
            self.parts.check(first, &bytes)?;
            Ok(bytes)
        });
        let piece: Arc<[u8]> = self.shared.noted(read)?.into();
        if piece.len() <= LARGEST {
            CACHE.put(key, &piece);
        }
        Ok(piece)
    }
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealed").finish_non_exhaustive()
    }
}

impl HasLen for Sealed {
    fn len(&self) -> usize {
        self.parts.length
    }
}

impl FileHandle for Sealed {
    fn read_bytes(&self, range: Range<usize>) -> io::Result<OwnedBytes> {
        self.read(range)
    }
}

/// The last lines of a list: what its name is, and the seals of all files, if it is [`META`].
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Colophon {
    name: String,
    seals: BTreeMap<String, Seal>,
}

fn name_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

impl Directory for Files {
    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        match self.file(&name_of(path)) {
            Ok(file) => Ok(Arc::new(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(OpenReadError::FileDoesNotExist(path.to_owned()))
            }
            Err(error) => Err(OpenReadError::wrap_io_error(error, path.to_owned())),
        }
    }

    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        let file = self.inner.open_write(path)?;
        let name = name_of(path);
        let files = self.clone();
        let sealed = move |seal| {
            files.seals().insert(name.clone(), seal);
        };
        let file = Sealing::new(file, name_of(path), sealed);
        Ok(WritePtr::new(Box::new(file)))
    }

    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        self.inner.delete(path)?;
        self.seals().remove(&name_of(path));
        Ok(())
    }

    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        self.inner.exists(path)
    }

    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        let list = self.inner.atomic_read(path)?;
        let (list, colophon) = self
            .damaged(read_list(list))
            .and_then(|(list, colophon)| {
                let is_it = colophon.name == name_of(path);
                self.damaged(
                    is_it
                        .then_some((list, colophon))
                        .ok_or(NotWhole::OtherFile.into()),
                )
            })
            .map_err(|error| OpenReadError::wrap_io_error(error, path.to_owned()))?;
        // Only when it is opened. Later the files that were written since are known as well.
        let mut seals = self.seals();
        if seals.is_empty() {
            *seals = colophon.seals;
        }
        Ok(list)
    }

    fn atomic_write(&self, path: &Path, list: &[u8]) -> io::Result<()> {
        let name = name_of(path);
        let seals = if name == META {
            self.seals().clone()
        } else {
            BTreeMap::new()
        };
        let mut list = list.to_vec();
        let start = u64::try_from(list.len()).unwrap_or(u64::MAX);
        serde_json::to_writer(&mut list, &Colophon { name, seals })?;
        list.extend(start.to_le_bytes());
        list.extend_from_slice(Sha256::digest(&list).as_slice());
        self.inner.atomic_write(path, &list)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.inner.sync_directory()
    }

    fn acquire_lock(&self, lock: &Lock) -> Result<DirectoryLock, LockError> {
        self.inner.acquire_lock(lock)
    }

    fn watch(&self, callback: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.inner.watch(callback)
    }
}

fn read_list(mut list: Vec<u8>) -> io::Result<(Vec<u8>, Colophon)> {
    let checksum = list.split_off(list.len().saturating_sub(LIST_CHECKSUM));
    if checksum.as_slice() != Sha256::digest(&list).as_slice() {
        return Err(NotWhole::End.into());
    }
    let start = list.split_off(list.len().saturating_sub(8));
    let start = <[u8; 8]>::try_from(start.as_slice()).map_err(io::Error::other)?;
    let start = usize::try_from(u64::from_le_bytes(start)).map_err(io::Error::other)?;
    let colophon = serde_json::from_slice(list.get(start..).unwrap_or_default())?;
    list.truncate(start);
    Ok((list, colophon))
}
