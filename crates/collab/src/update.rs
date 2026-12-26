//! The kinds of bytes a room handles. All are Yjs' V1 encoding, and mixing them up loses text.

use bytes::Bytes;

/// The bytes that the engine wrote, without the room that it left for more. That can be as much again,
/// and would be kept with them.
pub(crate) fn trimmed(bytes: Vec<u8>) -> Bytes {
    bytes.into_boxed_slice().into()
}

/// An update exactly as its author's editor made it. It names what the author deleted, which is
/// how text that dies with it unseen can be told apart, so it is stored and sent on as it is.
///
/// It is not stored yet, and so nobody but its author may see it: a frame takes only a
/// [`StoredUpdate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalUpdate(Bytes);

impl OriginalUpdate {
    #[must_use]
    pub fn new(bytes: Bytes) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// With bytes of its own. A frame can be a small part of the buffer that it was read into, which it
    /// would keep for as long as the update is kept.
    pub(crate) fn on_its_own(&self) -> Self {
        Self(Bytes::copy_from_slice(&self.0))
    }

    /// After the commit. Private to the crate: only a finished batch does this.
    pub(crate) fn stored(&self) -> StoredUpdate {
        StoredUpdate(self.0.clone())
    }
}

/// An entry of the log: an update that is in the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredUpdate(Bytes);

impl StoredUpdate {
    /// For bytes that were read from the log.
    #[must_use]
    pub fn from_log(bytes: Bytes) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Everything somebody lacks, as the engine encodes it. It no longer tells what each author
/// deleted, so it is good for a document that is opened and for nothing else: never store it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference(Bytes);

impl Difference {
    #[must_use]
    pub fn new(bytes: Bytes) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// How far a document has come, by client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateVector(Bytes);

impl StateVector {
    /// Whether it is that of an empty document.
    #[must_use]
    pub fn is_nothing(&self) -> bool {
        self.as_bytes() == [0]
    }

    #[must_use]
    pub fn new(bytes: Bytes) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}
