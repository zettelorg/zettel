//! What can go wrong with an index, and catching it. Nothing in this crate lets a panic out: the files
//! that Tantivy reads are only as good as the disk they are on.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};

use tantivy::TantivyError;
use tantivy::directory::error::{LockError, OpenDirectoryError, OpenReadError, OpenWriteError};

use crate::effort::Spent;

/// The index did not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum Broken {
    /// Reading failed, or something panicked. Nothing that this index says can be trusted: throw it away
    /// and build it again, with the reason [`RebuildReason::Damaged`](crate::RebuildReason::Damaged).
    #[error("the search index is damaged")]
    Damaged(#[source] Cause),
    /// Writing failed, for example because the disk is full. What was there before is as it was, so it
    /// can be tried again.
    #[error("the search index was not written")]
    NotWritten(#[source] Cause),
    /// There is another index where this one was, or none. It can still be searched, and never written again.
    #[error("the folder of the search index is gone")]
    Elsewhere,
    /// The system did not let it be read just now, for example because the program has too many open files.
    /// That says nothing about the index, so keep it and try again later. Only for reading: a change that
    /// fails like that is [`Broken::NotWritten`].
    #[error("the search index cannot be read now")]
    Unavailable(#[source] Cause),
    /// Nothing is wrong with the index, but this search is too much work. It is so for the same text and the
    /// same readable pages every time, whatever else is in the index.
    #[error("the search is too much work")]
    TooMuch,
}

/// Why.
#[derive(Debug, thiserror::Error)]
pub enum Cause {
    #[error("it panicked: {0}")]
    Panic(String),
    #[error("a file is not what was written")]
    File,
    #[error(transparent)]
    Error(Box<dyn std::error::Error + Send + Sync>),
}

impl From<TantivyError> for Cause {
    fn from(error: TantivyError) -> Self {
        Self::Error(Box::new(error))
    }
}

/// Runs something that reads the index.
pub(crate) fn reading<T>(read: impl FnOnce() -> tantivy::Result<T>) -> Result<T, Broken> {
    caught(read).map_err(|cause| {
        let error = match &cause {
            Cause::Error(error) => error.downcast_ref().and_then(of_system),
            Cause::Panic(_) | Cause::File => None,
        };
        match error {
            Some(error) if is_spent(error) => Broken::TooMuch,
            Some(error) if says_nothing(error) => Broken::Unavailable(cause),
            Some(_) | None => Broken::Damaged(cause),
        }
    })
}

/// The error of a read or write inside one of Tantivy.
fn of_system(error: &TantivyError) -> Option<&io::Error> {
    let (TantivyError::IoError(error)
    | TantivyError::OpenReadError(OpenReadError::IoError {
        io_error: error, ..
    })
    | TantivyError::OpenWriteError(OpenWriteError::IoError {
        io_error: error, ..
    })
    | TantivyError::OpenDirectoryError(OpenDirectoryError::IoError {
        io_error: error, ..
    })
    | TantivyError::LockFailure(LockError::IoError(error), _)) = error
    else {
        return None;
    };
    Some(error)
}

fn is_spent(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|error| error.is::<Spent>())
}

/// Whether an error says nothing about what is in a file. The system has none left that could be opened, or no
/// memory. If the file is not there, or cannot be read by the disk or by this program, that does say something: it
/// would be the same the next time, and an index is easily made anew.
pub(crate) fn says_nothing(error: &io::Error) -> bool {
    /// The disk cannot read it, a checksum of the file system is wrong, and its own lists are damaged. The
    /// numbers are those of Linux.
    const OF_CONTENT: [i32; 3] = [5, 74, 117];
    let is_of_system = error
        .raw_os_error()
        .is_some_and(|code| !OF_CONTENT.contains(&code));
    is_of_system
        && !matches!(
            error.kind(),
            io::ErrorKind::NotFound
                | io::ErrorKind::NotADirectory
                | io::ErrorKind::IsADirectory
                | io::ErrorKind::PermissionDenied
        )
}

/// Runs something that writes to it. A panic leaves threads and files in an unknown state, so that one
/// counts as damage.
pub(crate) fn writing<T>(write: impl FnOnce() -> tantivy::Result<T>) -> Result<T, Broken> {
    caught(write).map_err(|cause| match cause {
        Cause::Panic(_) | Cause::File => Broken::Damaged(cause),
        Cause::Error(_) => Broken::NotWritten(cause),
    })
}

fn caught<T>(run: impl FnOnce() -> tantivy::Result<T>) -> Result<T, Cause> {
    let run = || {
        #[cfg(test)]
        crate::testing::trip();
        run()
    };
    // Whoever gets the error drops what may have been left half done.
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(done) => done.map_err(Cause::from),
        Err(panic) => {
            let text = panic.downcast_ref::<String>().cloned();
            let text = text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()));
            Err(Cause::Panic(text.unwrap_or_default()))
        }
    }
}
