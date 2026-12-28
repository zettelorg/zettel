//! What does not come over from an export, and why.

/// Why a note is not imported. An entry that is no note at all has a [`crate::RejectedProblem`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkipReason {
    /// Its type has no counterpart.
    #[error("notes of this type are not supported")]
    UnsupportedType,
    /// It is a script or widget for Trilium.
    #[error("Trilium scripts are not imported")]
    Script,
    /// It is protected, and the export holds only a placeholder.
    #[error("the note is protected, and the export does not contain its content")]
    Protected,
    /// Its text was not exported as HTML.
    #[error("the text was exported as {format}; export as HTML instead")]
    UnsupportedFormat {
        /// The format as written.
        format: String,
    },
    /// The archive lacks its file or image.
    #[error("the archive does not contain the file")]
    MissingFile,
    /// Its content is over [`crate::Limits::max_body_bytes`], or its file over
    /// [`crate::Limits::max_entry_bytes`].
    #[error("the content is {size} bytes, over the limit")]
    ContentTooLarge {
        /// The size.
        size: u64,
    },
    /// Its content is packed in a way that this crate does not know. Trilium uses none of these, but whoever unpacks an
    /// export and packs it again may.
    #[error("the content is packed in an unknown way")]
    UnknownPacking,
}

/// A link that cannot be followed after the import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedLink {
    /// The address, shortened if it is very long.
    pub address: String,
    /// The link's text, shortened likewise.
    pub text: String,
    /// Why it cannot be followed.
    pub reason: UnresolvedReason,
}

/// Why a link cannot be followed after the import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedReason {
    /// Its target is not in the export.
    NotInExport,
    /// Its target is in the export but is skipped.
    TargetSkipped,
    /// Its target is an attachment whose content is not in the archive.
    FileMissing,
}
