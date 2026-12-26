//! What pages and people are called.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest as _, Sha256};
use zettel_api::{Block, BlockContent, DisplayName, Inline, PageId, PageTitle, UserId};

use crate::blocks::lines;

/// What pages and people are called for the one who reads or writes the Markdown. Leave out what they
/// may not see.
///
/// Reading needs them too. The text of a link to a page or a person is not kept if it is what we would
/// write there, since that changes with the title. Any other text is the author's, and stays. To find
/// out which names Markdown needs, read it without any and ask [`links()`](crate::blocks::links()).
#[derive(Debug, Clone, Default)]
pub struct Names {
    pub pages: BTreeMap<PageId, PageTitle>,
    pub people: BTreeMap<UserId, DisplayName>,
}

/// Which names were written into Markdown, in a few bytes. It is the same as long as the same page
/// would be written with the same names, whatever else changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NamesFingerprint([u8; Self::BYTES]);

impl NamesFingerprint {
    pub const BYTES: usize = 8;

    /// To send along with the Markdown.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; Self::BYTES] {
        self.0
    }

    /// What came back with it.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; Self::BYTES]) -> Self {
        Self(bytes)
    }
}

impl Names {
    /// The text of a link to a page.
    pub(super) fn page(&self, id: PageId) -> &str {
        let title = self.pages.get(&id).map(|title| title.as_str());
        title.filter(|title| !title.is_empty()).unwrap_or("Page")
    }

    /// The text of a mention, without the `@`.
    pub(super) fn person(&self, id: UserId) -> &str {
        self.people.get(&id).map_or("Someone", |name| name.as_str())
    }

    /// Of all names in the Markdown that [`render`](super::render()) makes of these blocks.
    ///
    /// Somebody who writes a page back as a whole sends the titles that they read. If those are not
    /// today's any more, they would be taken for the author's own words, and stay for every reader.
    #[must_use]
    pub fn fingerprint(&self, blocks: &[Block]) -> NamesFingerprint {
        let (mut pages, mut people) = (BTreeSet::new(), BTreeSet::new());
        for block in blocks {
            if let BlockContent::PageLink { page_id } = &block.content {
                pages.insert(*page_id);
            }
            for inline in lines(&block.content).into_iter().flatten() {
                match inline {
                    Inline::PageLink { page_id } => {
                        pages.insert(*page_id);
                    }
                    Inline::Mention { user_id, .. } => {
                        people.insert(*user_id);
                    }
                    Inline::Text { .. } | Inline::LineBreak => {}
                }
            }
        }
        let mut hash = Sha256::new();
        let mut add = |kind: u8, id: &[u8; 16], name: &str| {
            hash.update([kind]);
            hash.update(id);
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name);
        };
        for id in pages {
            add(0, id.0.as_bytes(), self.page(id));
        }
        for id in people {
            add(1, id.0.as_bytes(), self.person(id));
        }
        let hash = hash.finalize();
        let short = hash.first_chunk().copied().unwrap_or_default();
        NamesFingerprint(short)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It is compared with one that another version of the server may have made.
    #[test]
    fn a_fingerprint_is_the_same_in_every_version() {
        let page_id = PageId(uuid::Uuid::from_u128(1));
        let user_id = UserId(uuid::Uuid::from_u128(2));
        let mention = Inline::Mention { id: None, user_id };
        let blocks = [
            BlockContent::PageLink { page_id },
            BlockContent::Paragraph {
                text: vec![mention],
            },
        ]
        .map(Block::new);
        let mut names = Names::default();
        let title = PageTitle::try_from("Trip".to_owned()).unwrap();
        names.pages.insert(page_id, title);
        let fingerprint = names.fingerprint(&blocks);
        let bytes = [140, 62, 133, 107, 213, 195, 58, 133];
        assert_eq!(fingerprint.to_bytes(), bytes);
        assert_eq!(NamesFingerprint::from_bytes(bytes), fingerprint);
    }
}
