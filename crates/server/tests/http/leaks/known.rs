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
pub(super) const MARKS: [&str; 15] = [
    "SECRET-", "TEXT-", "LINK-", "TOKEN-", "OLD-", "ROOM-", "FILE-", "TAG-", "ZIP-", "NOTE-",
    "SAID-", "PROP-", "OPTION-", "VIEW-", "CELL-",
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

/// Every id in a text, whatever is around it.
pub(super) fn ids_in(text: &str) -> BTreeSet<Uuid> {
    const LENGTH: usize = 36;
    let is_id = |start: usize| text.get(start..start + LENGTH);
    (0..text.len())
        .filter_map(is_id)
        .filter(|word| word.as_bytes().get(8) == Some(&b'-'))
        .filter_map(|word| Uuid::try_parse(word).ok())
        .collect()
}

/// Whether there is something like the secret of a link, a session or a token in a text.
pub(super) fn has_secret(text: &str) -> bool {
    let is_digit = |byte: &u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte);
    text.as_bytes()
        .windows(64)
        .any(|word| word.iter().all(is_digit))
}
