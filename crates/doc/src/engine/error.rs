//! What can go wrong, by what the caller has to do about it.
//!
//! A [`Refusal`] left the document as it was: turn the peer away and carry on. After a [`Fault`]
//! nothing in the engine can be trusted: drop it and load the page again.

use thiserror::Error;

use super::anchor::RangeLimit;
use super::lib0::WireError;

/// Why something was turned away. The document is exactly as it was before.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Refusal {
    #[error("the update has {bytes} bytes, {max} are allowed")]
    UpdateTooLarge { bytes: usize, max: usize },
    #[error("the update has more than {max} structs or deleted ranges")]
    TooManyStructs { max: usize },
    #[error("the document would grow past {max} bytes")]
    DocumentTooLarge { max: usize },
    #[error("the document would have more than {max} blocks")]
    TooManyBlocks { max: usize },
    /// It builds on something that is not in the document. Honest updates never do: nobody is sent an
    /// edit before it is stored, and everybody sends their own in order. A crafted one would be a
    /// trap for whoever writes what it waits for.
    #[error("the update builds on something that is not in the document")]
    WouldWait,
    /// Yjs believes whoever writes under an id. The next words of its owner would then count as
    /// known, and be thrown away.
    #[error("the update writes under the id of client {client}")]
    OtherClient { client: u64 },
    #[error("the bytes are not valid: {0}")]
    Malformed(#[from] WireError),
    #[error("a document cannot hold {0}")]
    Unsupported(&'static str),
    #[error("a document has no part called {0:?}")]
    OtherRoot(String),
    #[error("the update would nest more than {max} elements")]
    NestedTooDeeply { max: usize },
    #[error("more than {max} clients would have written in the document")]
    TooManyClients { max: usize },
    /// The engine changes some numbers in marks when it encodes the document, 2^31 for example.
    #[error("the mark {0:?} holds a number that would not survive")]
    NumberInMark(String),
    #[error("the engine cannot read the update: {0}")]
    Undecodable(String),
}

/// Why the engine can no longer be used. What it did last must not be stored.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Fault {
    #[error("an earlier fault left the document unusable")]
    Unusable,
    #[error("the engine failed: {0}")]
    Failed(String),
    #[error("the document nests more than {max} elements")]
    NestedTooDeeply { max: usize },
    #[error("the document grew past {max} bytes")]
    DocumentTooLarge { max: usize },
    #[error("the engine panicked: {0}")]
    Panicked(String),
}

/// Why an update was not applied.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ApplyError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    Fault(#[from] Fault),
}

/// Why an edit is not possible. The document is exactly as it was before.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditRefusal {
    #[error("there is no such element")]
    NoSuchElement,
    #[error("the index is past the end of the {len} children")]
    IndexOutOfRange { len: usize },
    #[error("there is no such text")]
    NoSuchText,
    #[error("the range is not one in the {len} UTF-16 units of the text")]
    TextOutOfRange { len: usize },
    /// Yjs replaces both halves of a character that is cut in two.
    #[error("offset {at} is inside a character")]
    InsideCharacter { at: usize },
    #[error("the edit would nest more than {max} elements")]
    NestedTooDeeply { max: usize },
    #[error("the document would grow past {max} bytes")]
    DocumentTooLarge { max: usize },
    #[error("more than {max} clients would have written in the document")]
    TooManyClients { max: usize },
    /// Read the tree again: the paths in the edit may lead somewhere else by now.
    #[error("the document has changed since the tree was read")]
    Outdated,
    #[error("an element needs a name")]
    EmptyName,
    /// A crafted update put it there. Replacing everything removes it.
    #[error("there is content that is neither an element nor text")]
    ForeignContent,
    #[error("the mark {0:?} holds a number that would not survive")]
    NumberInMark(String),
    #[error("the place an end of the range points to is gone")]
    RangeGone,
    #[error("there is no text in the range")]
    EmptyRange,
    #[error(
        "the range has more text than one mark may be put on: {} UTF-16 units in {} texts", most.units, most.texts
    )]
    RangeTooLong { most: RangeLimit },
    #[error("some of the text in the range has {} marks of this kind already", most.overlap)]
    TooManyMarks { most: RangeLimit },
}

/// Why an edit was not made.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditError {
    #[error(transparent)]
    Refused(#[from] EditRefusal),
    #[error(transparent)]
    Fault(#[from] Fault),
}

/// Why there is no difference to a state vector.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiffError {
    #[error("the state vector is not valid: {0}")]
    StateVector(String),
    #[error(transparent)]
    Fault(#[from] Fault),
}

/// Why a stored page could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LoadError {
    #[error("the snapshot cannot be read: {0}")]
    Snapshot(String),
    #[error("entry {index} of the log cannot be read: {reason}")]
    LogEntry { index: usize, reason: String },
    #[error(transparent)]
    Fault(#[from] Fault),
}

/// Why there is no snapshot. The document is still usable: keep the log.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SnapshotError {
    /// The document encodes itself into something it cannot load. Only crafted updates do this.
    #[error("the snapshot cannot be loaded: {0}")]
    Unloadable(#[from] LoadError),
    #[error("the snapshot loads as a different document: its {0} differs")]
    Differs(&'static str),
    #[error(transparent)]
    Fault(#[from] Fault),
}
