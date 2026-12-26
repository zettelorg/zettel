//! Who wrote what: the id that Yjs gives each open copy of a document.

use super::wire::MAX_SAFE_INTEGER;

/// The id of one open copy of a document. Two copies must never write under the same id, so take a
/// new [`ClientId::random`] every time a document is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientId(u64);

impl ClientId {
    /// `None` when `id` is larger than JavaScript can hold exactly.
    #[must_use]
    pub fn new(id: u64) -> Option<Self> {
        (id <= MAX_SAFE_INTEGER).then_some(Self(id))
    }

    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}
