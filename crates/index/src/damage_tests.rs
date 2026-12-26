//! What happens to an index whose files are not what they were, or whose writer did not get far.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tantivy::directory::error::{DeleteError, LockError, OpenReadError, OpenWriteError};
use tantivy::directory::{
    AntiCallToken, DirectoryLock, FileHandle, Lock, MmapDirectory, TerminatingWrite, WatchCallback,
    WatchHandle, WritePtr,
};
use zettel_api::PageId;

use super::tests::{files, id, page, write};
use super::*;
use crate::Version;

/// The numbers of the pages with their versions.
pub(super) fn versions(index: &Index) -> Result<BTreeSet<(u128, u128)>, Broken> {
    let versions = index.versions()?.into_iter();
    Ok(versions
        .map(|(PageId(page), Version(version))| (page.as_u128(), version.as_u128()))
        .collect())
}

pub(super) fn open(folder: &Path) -> Option<Index> {
    match Index::open(folder) {
        Opened::Ready(index) => Some(*index),
        Opened::Rebuild(_) | Opened::Unavailable(_) => None,
    }
}

fn copy(from: &Path, to: &Path) {
    for file in fs::read_dir(from).unwrap().map(|entry| entry.unwrap()) {
        fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}

fn kind(file: &Path) -> Option<&std::ffi::OsStr> {
    file.extension()
}

#[test]
fn files_that_took_each_others_place_are_noticed() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let all = files(folder.path());
    let mut swapped = 0;
    for (at, one) in all.iter().enumerate() {
        for other in &all[at + 1..] {
            let contents = [one, other].map(|file| fs::read(file).unwrap());
            if contents[0] == contents[1] {
                continue;
            }
            fs::write(one, &contents[1]).unwrap();
            // One copied over the other, and then the two swapped.
            assert!(open(folder.path()).is_none(), "{one:?} is {other:?}");
            fs::write(other, &contents[0]).unwrap();
            assert!(open(folder.path()).is_none(), "{one:?} and {other:?}");
            fs::write(one, &contents[0]).unwrap();
            fs::write(other, &contents[1]).unwrap();
            swapped += usize::from(kind(one) == kind(other));
        }
    }
    assert!(swapped > 4, "{swapped}");
    assert!(open(folder.path()).is_some());
}

#[test]
fn a_list_says_which_one_it_is() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let read = |name: &str| {
        let files = Files::open(folder.path()).unwrap();
        files.atomic_read(Path::new(name)).is_ok()
    };
    assert!(read("meta.json") && read(".managed.json"));
    let path = |name| folder.path().join(name);
    fs::copy(path("meta.json"), path(".managed.json")).unwrap();
    assert!(read("meta.json") && !read(".managed.json"));
}

/// The name of a file is the same, but it is that of another commit.
#[test]
fn a_file_from_another_time_is_noticed() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let deleted = files(folder.path())
        .into_iter()
        .find(|file| kind(file).is_some_and(|kind| kind == "del"));
    let deleted = deleted.unwrap();
    // The same change to two copies, but for the page that is removed.
    let removing = |number: u32| {
        let copied = tempfile::tempdir().unwrap();
        copy(folder.path(), copied.path());
        let index = open(copied.path()).unwrap();
        let mut writer = index.writer().unwrap();
        writer.remove(PageId(id(number))).unwrap();
        writer.commit().unwrap();
        writer.close().unwrap();
        copied
    };
    let (one, other) = (removing(5), removing(6));
    let new = |folder: &Path| {
        let all = files(folder).into_iter();
        let is_new = |file: &PathBuf| {
            kind(file).is_some_and(|kind| kind == "del") && file.file_name() != deleted.file_name()
        };
        all.filter(is_new).collect::<Vec<_>>()
    };
    let (here, there) = (new(one.path()), new(other.path()));
    assert_eq!(here[0].file_name(), there[0].file_name());
    fs::copy(&there[0], &here[0]).unwrap();
    assert!(open(one.path()).is_none());
}

/// Fails from some step of writing on, once or for ever.
#[derive(Debug, Clone)]
struct Faulty {
    inner: MmapDirectory,
    left: Arc<AtomicUsize>,
    then: Then,
    joining: Joining,
}

/// How long the thread that joins files takes for a step.
#[derive(Debug, Clone)]
enum Joining {
    AtOnce,
    /// Very long, and no step of it ever fails. They are counted.
    Slowly(Arc<AtomicUsize>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    /// As on a full disk: something is removed, and the next step works.
    WorksAgain,
    /// As if the program was killed.
    Never,
}

impl Faulty {
    fn step(&self) -> io::Result<()> {
        let thread = std::thread::current();
        let is_joining = || thread.name().is_some_and(|name| name.starts_with("merge"));
        if let Joining::Slowly(steps) = &self.joining
            && is_joining()
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
            steps.fetch_add(1, Ordering::SeqCst);
            return Ok(());
        }
        // Files are joined in another thread, which takes its steps from the same number.
        let then = self.then;
        let next = |left: usize| match (left, then) {
            (0, Then::WorksAgain) => Some(usize::MAX),
            (0, Then::Never) => Some(0),
            (left, _) => Some(left - 1),
        };
        let before = self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, next);
        if before == Ok(0) {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        Ok(())
    }
}

struct FaultyFile(WritePtr, Faulty);

impl Write for FaultyFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.1.step()?;
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl TerminatingWrite for FaultyFile {
    fn terminate_ref(&mut self, token: AntiCallToken) -> io::Result<()> {
        self.1.step()?;
        self.0.terminate_ref(token)
    }
}

impl Directory for Faulty {
    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        self.inner.get_file_handle(path)
    }

    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        let failed = |error| DeleteError::IoError {
            io_error: Arc::new(error),
            filepath: path.to_owned(),
        };
        self.step().map_err(failed)?;
        self.inner.delete(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        self.inner.exists(path)
    }

    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        let failed = |error| OpenWriteError::wrap_io_error(error, path.to_owned());
        self.step().map_err(failed)?;
        let file = self.inner.open_write(path)?;
        Ok(WritePtr::new(Box::new(FaultyFile(file, self.clone()))))
    }

    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        self.inner.atomic_read(path)
    }

    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        self.step()?;
        self.inner.atomic_write(path, data)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.step()?;
        self.inner.sync_directory()
    }

    fn acquire_lock(&self, lock: &Lock) -> Result<DirectoryLock, LockError> {
        self.inner.acquire_lock(lock)
    }

    fn watch(&self, callback: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.inner.watch(callback)
    }
}

/// One change: a page is replaced, one is removed, and one is new.
pub(super) fn change(index: &Index) -> Result<(), Broken> {
    let mut writer = index.writer()?;
    for number in [7, 25, 40] {
        let version = Version(id(900));
        writer.put(&crate::Page {
            version,
            ..page(number, "Autumn garden")
        })?;
    }
    writer.remove(PageId(id(8)))?;
    writer.commit()?;
    writer.close()
}

/// Whatever step of a commit fails, the index is as it was or as it should be, and the same change can be
/// made again: with another writer at once, and after a new start.
#[test]
fn a_commit_that_fails_once_does_not_stop_the_next_one() {
    fail_at_each_step(Then::WorksAgain);
}

/// The disk is full, or the server ends there.
#[test]
fn a_commit_that_is_never_finished_does_not_stop_the_next_one() {
    fail_at_each_step(Then::Never);
}

fn fail_at_each_step(then: Then) {
    let start = tempfile::tempdir().unwrap();
    write(start.path());
    let before = versions(&open(start.path()).unwrap()).unwrap();
    let mut after = before.clone();
    after.retain(|(page, _)| ![7, 25, 40, 8].contains(page));
    after.extend([7, 25, 40].map(|page| (page, 900)));

    let mut steps = 0;
    loop {
        let folder = tempfile::tempdir().unwrap();
        copy(start.path(), folder.path());
        let faulty = Faulty {
            inner: MmapDirectory::open(folder.path()).unwrap(),
            left: Arc::new(AtomicUsize::new(steps)),
            then,
            joining: Joining::AtOnce,
        };
        let left = Arc::clone(&faulty.left);
        let files = Files::open(folder.path())
            .unwrap()
            .written_by(Box::new(faulty));
        let index = from_files(files).unwrap();
        let changed = change(&index);
        // Nothing failed any more: this was the last step.
        let is_through = (1..usize::MAX / 2).contains(&left.load(Ordering::SeqCst));
        left.store(usize::MAX, Ordering::SeqCst);
        assert!(
            !matches!(changed, Err(Broken::Damaged(_))),
            "{then:?} {steps}: {changed:?}"
        );
        if then == Then::WorksAgain {
            change(&index).unwrap_or_else(|error| panic!("{steps}: {error:?}"));
            assert_eq!(versions(&index).unwrap(), after, "{steps}");
        }
        drop(index);

        let index = open(folder.path()).unwrap_or_else(|| panic!("{then:?} {steps}"));
        let found = versions(&index).unwrap();
        assert!(
            found == before || found == after,
            "{then:?} {steps}: {found:?}"
        );
        assert!(changed.is_err() || found == after, "{then:?} {steps}");
        for _ in 0..2 {
            change(&index).unwrap_or_else(|error| panic!("{then:?} {steps}: {error:?}"));
        }
        assert_eq!(versions(&index).unwrap(), after);
        steps += 1;
        if is_through || steps == 80 {
            break;
        }
    }
    assert!(steps > 30, "{steps}");
}

#[test]
fn files_of_an_interrupted_list_are_removed() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path());
    let left = folder.path().join(".tmpAb3dE");
    fs::write(&left, "half a list").unwrap();
    let index = open(folder.path()).unwrap();
    assert!(left.exists());
    index.writer().unwrap();
    assert!(!left.exists());
}

/// One bit is changed while the index is open. Until somebody notices, all answers are right, and the
/// damage does not get into a new file.
#[test]
fn damage_to_an_open_index_never_becomes_an_answer() {
    let start = tempfile::tempdir().unwrap();
    write(start.path());
    let names: Vec<PathBuf> = files(start.path())
        .iter()
        .map(|file| PathBuf::from(file.file_name().unwrap()))
        .collect();
    let mut noticed = 0;
    for name in &names {
        let length = fs::metadata(start.path().join(name)).unwrap().len();
        let length = usize::try_from(length).unwrap();
        for at in (0..length).step_by((length / 6).max(1)) {
            let folder = tempfile::tempdir().unwrap();
            copy(start.path(), folder.path());
            let index = open(folder.path()).unwrap();
            let mut expected = versions(&index).unwrap();
            let file = folder.path().join(name);
            let mut content = fs::read(&file).unwrap();
            content[at] ^= 1 << (at % 8);
            fs::write(&file, content).unwrap();

            let mut go_on = || -> Result<(), Broken> {
                let mut writer = index.writer()?;
                // Often enough that files are joined.
                for number in 0..10 {
                    writer.remove(PageId(id(number)))?;
                    writer.put(&page(100 + number, "Autumn garden"))?;
                    writer.commit()?;
                    expected.retain(|(page, _)| *page != u128::from(number));
                    expected.insert((u128::from(100 + number), u128::from(200 + number)));
                    assert_eq!(versions(&index)?, expected);
                }
                writer.close()
            };
            match go_on() {
                Ok(()) => {
                    // A list is only read when an index is opened, and is written anew here.
                    let again = open(folder.path());
                    let found = again.map(|index| versions(&index).unwrap());
                    assert!(found.is_none_or(|found| found == expected), "{name:?} {at}");
                }
                Err(Broken::Damaged(_)) => noticed += 1,
                Err(other) => panic!("{name:?} {at}: {other:?}"),
            }
        }
    }
    assert!(noticed > 20, "{noticed}");
}

/// A program that reads a mapped file behind its end is killed.
#[test]
fn a_file_that_is_cut_off_while_the_index_is_open_is_noticed() {
    for length in [0, 100] {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path());
        let index = open(folder.path()).unwrap();
        for file in files(folder.path()) {
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_len(length)
                .unwrap();
        }
        let mut writer = index.writer();
        let commit = writer.as_mut().map_or(Ok(()), |writer| {
            writer.remove(PageId(id(1)))?;
            writer.commit()
        });
        assert!(writer.is_err() || commit.is_err(), "{length}");
        assert!(open(folder.path()).is_none());
    }
}

/// Whatever became of its own changes, nothing of a writer goes on once it is dropped.
#[test]
fn a_writer_that_is_dropped_has_ended() {
    for fails in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path());
        let steps = Arc::new(AtomicUsize::new(0));
        let faulty = Faulty {
            inner: MmapDirectory::open(folder.path()).unwrap(),
            left: Arc::new(AtomicUsize::new(usize::MAX)),
            then: Then::WorksAgain,
            joining: Joining::Slowly(Arc::clone(&steps)),
        };
        let left = Arc::clone(&faulty.left);
        let files = Files::open(folder.path()).unwrap();
        let index = from_files(files.written_by(Box::new(faulty))).unwrap();
        let mut writer = index.writer().unwrap();
        for number in 100..108 {
            writer.put(&page(number, "Garden")).unwrap();
            writer.commit().unwrap();
        }
        let stored = versions(&index).unwrap();
        if fails {
            left.store(0, Ordering::SeqCst);
            writer.put(&page(200, "Never stored")).unwrap();
        }
        drop(writer);
        assert!(!fails || left.load(Ordering::SeqCst) > 0, "nothing failed");
        let ended = steps.load(Ordering::SeqCst);
        assert!(ended > 0, "no files were joined");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(steps.load(Ordering::SeqCst), ended, "{fails}");
        drop(index);
        assert_eq!(versions(&open(folder.path()).unwrap()).unwrap(), stored);
    }
}
