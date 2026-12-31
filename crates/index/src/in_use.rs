//! Files that somebody still reads. They are opened anew for each piece, so one that is not needed any more
//! must stay until its last reader is gone: a view of an earlier commit goes on reading what Tantivy has
//! joined into another file meanwhile. That holds in memory as well: Tantivy asks for a file of such a view by its
//! name once more to say how large it is.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tantivy::Directory as _;
use tantivy::directory::RamDirectory;

#[derive(Debug, Default)]
pub(crate) struct InUse {
    all: Mutex<BTreeMap<PathBuf, Use>>,
    /// Where the files are, if they are not on the disk.
    memory: Option<RamDirectory>,
}

#[derive(Debug)]
struct Use {
    readers: usize,
    then: Then,
}

/// What becomes of a file after its last reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    Stay,
    Go,
}

/// Keeps a file where it is.
#[derive(Debug)]
pub(crate) struct Reader {
    files: Arc<InUse>,
    path: PathBuf,
}

impl InUse {
    pub(crate) fn in_memory(memory: RamDirectory) -> Self {
        Self {
            memory: Some(memory),
            ..Self::default()
        }
    }

    fn all(&self) -> MutexGuard<'_, BTreeMap<PathBuf, Use>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn reader(self: &Arc<Self>, path: PathBuf) -> Reader {
        let mut all = self.all();
        let file = all.entry(path.clone()).or_insert(Use {
            readers: 0,
            then: Then::Stay,
        });
        file.readers += 1;
        Reader {
            files: Arc::clone(self),
            path,
        }
    }

    pub(crate) fn has(&self, path: &Path) -> bool {
        self.all().contains_key(path)
    }

    /// Removes a file with `remove`, or if somebody reads it as soon as nobody does.
    pub(crate) fn remove<E>(
        &self,
        path: &Path,
        remove: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let mut all = self.all();
        match all.get_mut(path) {
            Some(file) => {
                file.then = Then::Go;
                Ok(())
            }
            None => remove(),
        }
    }
}

impl Reader {
    /// The name of the file in its folder.
    pub(crate) fn name(&self) -> &Path {
        self.path.file_name().map_or(&self.path, Path::new)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut all = self.files.all();
        let Some(file) = all.get_mut(&self.path) else {
            return;
        };
        file.readers -= 1;
        if file.readers == 0 {
            let then = file.then;
            all.remove(&self.path);
            if then == Then::Go {
                // If it cannot be removed now, the next writer does it. In memory nothing keeps it from going.
                let _removed: io::Result<()> = match &self.files.memory {
                    Some(memory) => memory.delete(&self.path).map_err(io::Error::other),
                    None => std::fs::remove_file(&self.path),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_goes_after_its_last_reader() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        std::fs::write(&path, "text").unwrap();
        let files = Arc::new(InUse::default());
        let remove = || files.remove(&path, || std::fs::remove_file(&path));
        let (one, other) = (files.reader(path.clone()), files.reader(path.clone()));
        remove().unwrap();
        drop(one);
        assert!(path.exists() && files.has(&path));
        drop(other);
        assert!(!path.exists() && !files.has(&path));

        std::fs::write(&path, "text").unwrap();
        drop(files.reader(path.clone()));
        assert!(path.exists(), "nobody wanted it to go");
        remove().unwrap();
        assert!(!path.exists());
        assert!(remove().is_err());
    }
}
