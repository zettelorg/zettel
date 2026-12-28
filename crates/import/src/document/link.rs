//! Link targets.

use std::fmt;
use std::sync::Arc;

use crate::archive::EntryPath;
use crate::tree::{AttachmentId, NoteId};

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// Another note in the export that is imported too, by its id in Trilium.
    Note {
        /// The note.
        note: NoteId,
        /// Whether the link's text is the note's title or the author's own.
        text: NoteLinkText,
    },
    /// A file in the archive.
    File(Arc<FileRef>),
    /// An address outside the export.
    External(ExternalUrl),
}

/// Who chose the text of a link to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteLinkText {
    /// Trilium: the text is the note's title and follows it.
    Title,
    /// The author.
    Custom,
}

/// A file in the archive, with what is needed to store it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRef {
    /// The archive entry holding the content.
    pub entry: EntryPath,
    /// What in Trilium the file is.
    pub source: FileSource,
    /// A name to show. It comes from the user and is not safe as a path.
    pub name: String,
    /// The MIME type the export claims; empty if it names none. Do not trust it.
    pub mime: String,
}

/// What in Trilium a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSource {
    /// The content of a file or image note.
    Note(NoteId),
    /// An attachment.
    Attachment {
        /// The attachment.
        id: AttachmentId,
        /// The note that owns it.
        owner: NoteId,
    },
}

/// An absolute address with a scheme that is safe to follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalUrl(String);

/// The address is not absolute, or its scheme is not on the allowlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a safe absolute address")]
pub struct InvalidUrl;

/// Longest accepted address. Browsers and servers stop at about this length.
const MAX_URL_BYTES: usize = 8 * 1024;

/// An allowlist, because an unknown scheme may run code or open a local program.
const SAFE_SCHEMES: [&str; 13] = [
    "http", "https", "mailto", "tel", "sms", "ftp", "ftps", "sftp", "geo", "magnet", "matrix",
    "xmpp", "irc",
];

impl ExternalUrl {
    /// Accepts an absolute address with a safe scheme. Control characters, which browsers skip
    /// and which could therefore disguise a scheme, are removed first.
    ///
    /// # Errors
    /// [`InvalidUrl`] for relative addresses, for schemes such as `javascript` and `file`, and for
    /// anything over 8 KiB.
    pub fn parse(address: &str) -> Result<Self, InvalidUrl> {
        let address: String = address.chars().filter(|c| !c.is_control()).collect();
        let address = address.trim();
        let (scheme, rest) = address.split_once(':').ok_or(InvalidUrl)?;
        let is_safe = SAFE_SCHEMES
            .iter()
            .any(|safe| scheme.eq_ignore_ascii_case(safe));
        match is_safe && !rest.is_empty() && address.len() <= MAX_URL_BYTES {
            true => Ok(Self(address.to_owned())),
            false => Err(InvalidUrl),
        }
    }

    /// The address as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExternalUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_absolute_addresses() {
        for good in [
            "https://a.example/x?y#z",
            "HTTP://a",
            "mailto:a@b.example",
            "tel:+1",
        ] {
            assert_eq!(ExternalUrl::parse(good).unwrap().as_str(), good);
        }
        for bad in [
            "javascript:alert(1)",
            "java\nscript:alert(1)",
            "\u{1}javascript:alert(1)",
            "data:text/html,x",
            "file:///etc/passwd",
            "page.html",
            "https:",
            &format!("https://a.example/{}", "x".repeat(MAX_URL_BYTES)),
            "",
        ] {
            assert_eq!(ExternalUrl::parse(bad), Err(InvalidUrl), "{bad:?}");
        }
    }
}
