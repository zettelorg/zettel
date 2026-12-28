//! Ids assigned by Trilium.

use std::fmt;
use std::sync::Arc;

/// Longest accepted id. Trilium's own ids are 12 characters.
const MAX_ID_BYTES: usize = 64;

/// An id is missing, too long, or has characters that ids never contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a valid id")]
pub struct InvalidId;

fn validate(id: &str) -> Result<Arc<str>, InvalidId> {
    let is_valid = (1..=MAX_ID_BYTES).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    match is_valid {
        true => Ok(id.into()),
        false => Err(InvalidId),
    }
}

/// The id of a note in the source Trilium instance. Clones share the text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteId(Arc<str>);

/// The id of an attachment in the source Trilium instance. Clones share the text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AttachmentId(Arc<str>);

impl NoteId {
    /// Validates an id: 1 to 64 ASCII letters, digits, `_`, `-` or `.`.
    ///
    /// # Errors
    /// [`InvalidId`] for anything else.
    pub fn parse(id: &str) -> Result<Self, InvalidId> {
        validate(id).map(Self)
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AttachmentId {
    /// Validates an id by the same rules as [`NoteId::parse`].
    ///
    /// # Errors
    /// [`InvalidId`] for anything else.
    pub fn parse(id: &str) -> Result<Self, InvalidId> {
        validate(id).map(Self)
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for AttachmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
