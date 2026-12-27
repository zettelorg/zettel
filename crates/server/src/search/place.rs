//! The folder that the indexes are in.
//!
//! An index has the words of all pages, whoever may read them. So nobody else on this machine may look into the
//! folder, nor put one there. If it is not certain that this is so, indexes live in memory.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, Permissions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, ensure};
use uuid::Uuid;
use zettel_api::WorkspaceId;

use super::copy::Ended;

/// Read, write and enter, for the owner.
const PRIVATE: u32 = 0o700;
/// Every permission of anybody else.
const OTHERS: u32 = 0o077;

/// An index that takes the place of another one when it is complete.
const NEW: &str = "new";
/// One that is no longer used.
const OLD: &str = "old";

/// How often to try to get the folder from a server that is stopping, and how long to wait in between.
const TRIES: u32 = 40;
const PAUSE: Duration = Duration::from_millis(500);

/// A folder that belongs to this server alone.
#[derive(Debug)]
pub(super) struct Folder {
    path: PathBuf,
    /// Another server gets the folder when this is closed.
    _lock: File,
}

/// The folders of the index of one workspace.
#[derive(Debug, Clone)]
pub(super) struct IndexFolder {
    pub(super) current: PathBuf,
    /// Where one is made while the current one is still used.
    pub(super) next: PathBuf,
    old: PathBuf,
}

impl Folder {
    /// Takes `<cache>/search`, and makes it if need be.
    ///
    /// Fails if anybody else could have a part in it, or another server has it and does not give it back.
    pub(super) async fn take(cache: PathBuf) -> anyhow::Result<Self> {
        for _ in 1..TRIES {
            let cache = cache.clone();
            if let Some(folder) = blocking(move || Self::try_take(&cache)).await? {
                return Ok(folder);
            }
            tokio::time::sleep(PAUSE).await;
        }
        let folder = blocking(move || Self::try_take(&cache)).await?;
        folder.context("another server uses this folder")
    }

    /// `None` if another server has it.
    fn try_take(cache: &Path) -> anyhow::Result<Option<Self>> {
        let path = cache.join("search");
        secure(&path)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join("lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self { path, _lock: lock })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    /// Removes whatever belongs to none of these workspaces, and what was not finished.
    pub(super) fn tidy(&self, workspaces: &[WorkspaceId]) -> io::Result<()> {
        let known: HashSet<Uuid> = workspaces.iter().map(|workspace| workspace.0).collect();
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            let id = entry.file_name().to_str().map(Uuid::try_parse);
            let is_known = matches!(id, Some(Ok(id)) if known.contains(&id));
            if !is_known && entry.file_type()?.is_dir() {
                remove(&entry.path())?;
            }
        }
        Ok(())
    }

    pub(super) fn index(&self, workspace: WorkspaceId) -> IndexFolder {
        let current = self.path.join(workspace.0.to_string());
        let other = |name: &str| current.with_extension(OsStr::new(name));
        IndexFolder {
            next: other(NEW),
            old: other(OLD),
            current,
        }
    }
}

impl IndexFolder {
    /// Puts the next one in the place of the current one. No writer may have either open.
    pub(super) fn swap(&self, _: &Ended) -> io::Result<()> {
        remove(&self.old)?;
        match fs::rename(&self.current, &self.old) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            Ok(()) | Err(_) => {}
        }
        if let Err(error) = fs::rename(&self.next, &self.current) {
            // The old one goes on.
            fs::rename(&self.old, &self.current)?;
            return Err(error);
        }
        remove(&self.old)
    }

    /// Removes one that was not finished, and with it what it takes on the disk.
    pub(super) fn clear_next(&self) -> io::Result<()> {
        remove(&self.next)
    }

    /// Whether there is an index.
    pub(super) fn is_there(&self) -> bool {
        self.current.exists()
    }

    /// Makes room for an index in `folder`, one of these. Somebody may have deleted the whole cache, and whoever
    /// makes it again must not leave it open to others.
    pub(super) fn prepare(folder: &Path) -> anyhow::Result<()> {
        folder.parent().map_or(Ok(()), secure)?;
        Ok(remove(folder)?)
    }

    /// Removes everything.
    pub(super) fn clear(&self) -> io::Result<()> {
        [&self.current, &self.next, &self.old]
            .into_iter()
            .try_for_each(|folder| remove(folder))
    }
}

/// Removes a folder with everything in it, if there is one. Also one that somebody has closed: it is this server's.
fn remove(folder: &Path) -> io::Result<()> {
    let mut removed = fs::remove_dir_all(folder);
    if removed
        .as_ref()
        .is_err_and(|it| it.kind() == io::ErrorKind::PermissionDenied)
    {
        fs::set_permissions(folder, Permissions::from_mode(PRIVATE))?;
        removed = fs::remove_dir_all(folder);
    }
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    tokio::task::spawn_blocking(work).await?
}

/// Makes the folder of the indexes and the one that it is in, and looks whether anybody else could have a part in
/// them. `path` itself is this server's alone.
fn secure(path: &Path) -> anyhow::Result<()> {
    if let Some(cache) = path.parent() {
        let named = || cache.display().to_string();
        make_private(cache).with_context(named)?;
        let (found, me) = look(cache).with_context(named)?;
        is_trusted(found, me).with_context(named)?;
    }
    let named = || path.display().to_string();
    make_private(path).with_context(named)?;
    let (found, me) = look(path).with_context(named)?;
    ensure!(
        found.owner == me,
        "{} belongs to somebody else",
        path.display()
    );
    if found.mode & OTHERS != 0 {
        // Only its owner or root can have opened it, such as Kubernetes for the group of a volume.
        fs::set_permissions(path, Permissions::from_mode(PRIVATE)).with_context(named)?;
    }
    Ok(())
}

/// Nobody can put anything there between making the folder and closing it to others: it is made closed.
fn make_private(folder: &Path) -> anyhow::Result<()> {
    if let Some(above) = folder.parent() {
        fs::create_dir_all(above)?;
    }
    match DirBuilder::new().mode(PRIVATE).create(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error.into()),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Whose a folder is, and what it lets others do.
#[derive(Debug, Clone, Copy)]
struct Found {
    owner: u32,
    mode: u32,
}

/// Whether the folder of the indexes may be in this one. Whoever can write here could put another one in its place.
///
/// Root can do that anyway. So a folder that root has provided is taken as it is, whoever can write there: that is how
/// container platforms hand out volumes.
fn is_trusted(Found { owner, mode }: Found, me: u32) -> anyhow::Result<()> {
    ensure!(owner == me || owner == 0, "it belongs to somebody else");
    ensure!(owner == 0 || mode & OTHERS == 0, "others can look into it");
    Ok(())
}

/// What a folder is like, and who this server is. Fails if it cannot write there.
fn look(folder: &Path) -> anyhow::Result<(Found, u32)> {
    let found = fs::symlink_metadata(folder)?;
    ensure!(found.is_dir(), "it is no folder, or a link to one");
    // Whoever makes a file owns it. There is no other way to know who this is without `unsafe`.
    let probe = folder.join(format!("probe-{}", Uuid::now_v7()));
    let made = File::options().create_new(true).write(true).open(&probe)?;
    let me = made.metadata()?.uid();
    fs::remove_file(&probe)?;
    let found = Found {
        owner: found.uid(),
        mode: found.mode(),
    };
    Ok((found, me))
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
