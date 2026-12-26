//! One `ztl` at a time changes the files of a folder. What is read after getting the lock is what will be
//! replaced, so nobody's change is lost.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::files;
use crate::output::note;
use crate::problem::Problem;

/// Held until it is dropped.
#[derive(Debug)]
pub(crate) struct Lock {
    /// The system takes the lock away when this is closed, however the program ends.
    _held: File,
}

/// How long to wait for another `ztl`.
struct Patience {
    /// Then somebody should know why nothing happens.
    quiet: Duration,
    limit: Duration,
    /// Between two tries.
    pause: Duration,
}

const PATIENCE: Patience = Patience {
    quiet: Duration::from_secs(1),
    limit: Duration::from_secs(30),
    pause: Duration::from_millis(20),
};

/// Gets the lock for changing `path`, and makes sure that a file can be written there. So whoever has it can
/// do something on the server whose result has to be kept.
pub(crate) fn to_write(path: &Path) -> Result<Lock, Problem> {
    let folder = path.parent().unwrap_or(Path::new("/"));
    let held = folder.join(".lock");
    files::make(folder).map_err(Problem::here(format!("cannot write {}", path.display())))?;
    let mut options = OpenOptions::new();
    let options = options.write(true).create(true).truncate(false).mode(0o600);
    let file = options.open(&held);
    let file = file.map_err(Problem::here(format!("cannot write {}", held.display())))?;
    let shown = folder.display().to_string();
    wait(|| file.try_lock(), &PATIENCE, &shown, note)?;
    let lock = Lock { _held: file };
    files::try_writing(&lock, path)?;
    Ok(lock)
}

/// Tries until it has the lock. Where there are no locks, as on some network drives, it goes on without one:
/// two at the same time are rare, and signing in has to work.
fn wait(
    mut attempt: impl FnMut() -> Result<(), TryLockError>,
    patience: &Patience,
    folder: &str,
    mut say: impl FnMut(&str),
) -> Result<(), Problem> {
    let started = Instant::now();
    let mut is_said = false;
    loop {
        match attempt() {
            Ok(()) => return Ok(()),
            Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(TryLockError::Error(error)) => {
                say(&format!(
                    "{folder} cannot be locked ({error}). Do not run another `ztl login` or `ztl logout` \
                     at the same time."
                ));
                return Ok(());
            }
            Err(TryLockError::WouldBlock) => {}
        }
        let waited = started.elapsed();
        if waited >= patience.limit {
            return Err(Problem::Other(format!(
                "another ztl is still changing {folder}. Wait until it is done, or end it, and try again"
            )));
        }
        if waited >= patience.quiet && !is_said {
            say(&format!(
                "Another ztl is changing {folder}. Waiting for it."
            ));
            is_said = true;
        }
        sleep(patience.pause);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Patience = Patience {
        quiet: Duration::from_millis(10),
        limit: Duration::from_millis(40),
        pause: Duration::from_millis(1),
    };

    fn waited(attempt: impl FnMut() -> Result<(), TryLockError>) -> (bool, Vec<String>) {
        let mut said = Vec::new();
        let done = wait(attempt, &SHORT, "/home/ana", |text| {
            said.push(text.to_owned())
        });
        (done.is_ok(), said)
    }

    #[test]
    fn it_waits_and_says_so_and_does_not_wait_for_ever() {
        assert_eq!(waited(|| Ok(())), (true, vec![]));
        let (done, said) = waited(|| Err(TryLockError::WouldBlock));
        assert!(!done);
        assert_eq!(said, ["Another ztl is changing /home/ana. Waiting for it."]);
        let mut tries = 0;
        let (done, said) = waited(|| {
            tries += 1;
            if tries < 3 {
                Err(TryLockError::WouldBlock)
            } else {
                Ok(())
            }
        });
        assert_eq!((done, said.len()), (true, 0));
    }

    #[test]
    fn it_goes_on_where_nothing_can_be_locked() {
        let (done, said) = waited(|| Err(TryLockError::Error(io::ErrorKind::Unsupported.into())));
        assert!(done);
        assert!(
            said[0].starts_with("/home/ana cannot be locked"),
            "{said:?}"
        );
        let mut tries = 0;
        let (done, said) = waited(|| {
            tries += 1;
            if tries == 1 {
                Err(TryLockError::Error(io::ErrorKind::Interrupted.into()))
            } else {
                Ok(())
            }
        });
        assert_eq!((done, said.len()), (true, 0));
    }

    #[test]
    fn a_lock_is_worth_nothing_where_no_file_can_be_written() {
        let folder = std::env::temp_dir().join(format!("ztl-lock-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        // Nobody can make a file next to where it leads, not even root.
        let settings = folder.join("config.toml");
        std::os::unix::fs::symlink("/proc/version", &settings).unwrap();
        let (refused, other) = (to_write(&settings), to_write(&folder.join("other")));
        let left = std::fs::read_dir(&folder).unwrap().count();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .starts_with("cannot write /proc/version")
        );
        assert!(other.is_ok());
        assert_eq!(left, 2, "the link and the lock");
    }
}
