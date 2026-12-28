//! What is found out about a file while its bytes go by.

use sha2::{Digest as _, Sha256};
use zettel_db::files::{Sha256Hash, Stored};
use zettel_doc::media::{MediaType, sniff};

/// About the pieces of a file so far.
#[derive(Debug, Clone, Default)]
pub(crate) struct Findings {
    size: u64,
    /// By the first piece. A file without one is unknown.
    media: Option<MediaType>,
    hash: Sha256,
}

impl Findings {
    /// Looks at the next piece. This takes a moment for a large one.
    pub(crate) fn add(&mut self, piece: &[u8]) {
        self.media.get_or_insert_with(|| sniff(piece));
        self.size += piece.len() as u64;
        self.hash.update(piece);
    }

    pub(crate) fn stored(self) -> Stored {
        Stored {
            size: self.size,
            sha256: Sha256Hash(self.hash.finalize().into()),
            media: self.media.unwrap_or(MediaType::Unknown),
        }
    }
}
