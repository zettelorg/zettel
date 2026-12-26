//! What can go wrong with an index, and catching it. Nothing in this crate lets a panic out: the files
//! that Tantivy reads are only as good as the disk they are on.

use std::panic::{AssertUnwindSafe, catch_unwind};

use tantivy::TantivyError;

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
    caught(read).map_err(|cause| match cause {
        Cause::Error(error) if is_spent(&*error) => Broken::TooMuch,
        Cause::Error(_) | Cause::Panic(_) | Cause::File => Broken::Damaged(cause),
    })
}

fn is_spent(error: &(dyn std::error::Error + 'static)) -> bool {
    match error.downcast_ref() {
        Some(TantivyError::IoError(error)) => {
            error.get_ref().is_some_and(|error| error.is::<Spent>())
        }
        Some(_) | None => false,
    }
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
