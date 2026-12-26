//! A folder that notices when its lists were changed.
//!
//! Tantivy puts a checksum at the end of every file, but not of the two that say which files there are:
//! `meta.json` and `.managed.json`. With one bit of them changed an index opens, and has other pages.

use std::io;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest as _, Sha256};
use tantivy::Directory;
use tantivy::directory::error::{DeleteError, LockError, OpenReadError, OpenWriteError};
use tantivy::directory::{DirectoryLock, FileHandle, Lock, WatchCallback, WatchHandle, WritePtr};

/// The length of the checksum at the end of a list.
const SEAL: usize = 32;

#[derive(Debug, Clone)]
pub(crate) struct Sealed(pub(crate) Box<dyn Directory>);

impl Directory for Sealed {
    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        let mut data = self.0.atomic_read(path)?;
        let seal = data.split_off(data.len().saturating_sub(SEAL));
        if seal.as_slice() == Sha256::digest(&data).as_slice() {
            Ok(data)
        } else {
            let error = io::Error::new(io::ErrorKind::InvalidData, "the checksum is wrong");
            Err(OpenReadError::wrap_io_error(error, path.to_path_buf()))
        }
    }

    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        let sealed = [data, Sha256::digest(data).as_slice()].concat();
        self.0.atomic_write(path, &sealed)
    }

    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        self.0.get_file_handle(path)
    }

    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        self.0.delete(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        self.0.exists(path)
    }

    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        self.0.open_write(path)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.0.sync_directory()
    }

    fn acquire_lock(&self, lock: &Lock) -> Result<DirectoryLock, LockError> {
        self.0.acquire_lock(lock)
    }

    fn watch(&self, callback: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.0.watch(callback)
    }
}
