//! What an answer may name, and how a test finds that in a text.

use std::collections::BTreeSet;

use uuid::Uuid;

/// Everything that an answer to somebody may name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Known {
    pub(super) ids: BTreeSet<Uuid>,
    /// Titles of pages and names of spaces.
    pub(super) marks: BTreeSet<String>,
}

impl Known {
    pub(super) fn and(mut self, other: Self) -> Self {
        self.ids.extend(other.ids);
        self.marks.extend(other.marks);
        self
    }

    pub(super) fn is_within(&self, other: &Self) -> bool {
        self.ids.is_subset(&other.ids) && self.marks.is_subset(&other.marks)
    }
}

/// What each kind of mark begins with. A number and a dot follow.
pub(super) const MARKS: [&str; 10] = [
    "SECRET-", "TEXT-", "TOKEN-", "OLD-", "ROOM-", "FILE-", "TAG-", "ZIP-", "NOTE-", "SAID-",
];

/// The words in a text that belong to one thing and to nothing else: `SECRET-12.`, `ROOM-3.`, `FILE-1.` and so
/// on.
pub(super) fn marks(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for word in MARKS {
        for (at, _) in text.match_indices(word) {
            let end = text[at..].find('.').map_or(text.len(), |end| at + end + 1);
            found.insert(text[at..end].to_owned());
        }
    }
    found
}
