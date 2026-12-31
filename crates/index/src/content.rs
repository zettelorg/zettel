//! What tells two pages apart that say the same: a number that is made of all of a page.

use zettel_find::constants::COPY_WORDS;
use zettel_text::{Block, BlockKind};

/// No page has it. One that says next to nothing gets it: two pages called "Notes" with nothing on them are no copies.
pub(crate) const NO_CONTENT: u64 = 0;

/// The number of a page with so many words of text: the same for two pages with one title and one text, and else another
/// one. It is made of every letter, so pages that were made from one template and filled in are no copies of each other.
pub(crate) fn content_of(title: &str, body: &[Block<'_>], words: u64) -> u64 {
    if words < u64::from(COPY_WORDS) {
        return NO_CONTENT;
    }
    let mut content = Content::default();
    content.add(title);
    for block in body {
        content.add(match block.kind {
            BlockKind::Heading => "#",
            BlockKind::Text | BlockKind::Tag | BlockKind::Comment => "",
        });
        content.add(block.text);
    }
    content.0.max(NO_CONTENT + 1)
}

/// FNV-1a. It is no secret and nobody is kept out by it: whoever makes two texts with one number has them listed one after
/// the other. The hash of the standard library may be another one in the next version, while an index is kept.
struct Content(u64);

impl Default for Content {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Content {
    /// Adds a text and its end, so that no two lists of texts are one.
    fn add(&mut self, text: &str) {
        for byte in text.bytes().chain([0xff]) {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_text_under_the_same_title_has_the_same_number() {
        let of = |title: &str, lines: &[&str], words| {
            let body: Vec<_> = lines
                .iter()
                .map(|text| Block {
                    kind: BlockKind::Text,
                    text,
                })
                .collect();
            content_of(title, &body, words)
        };
        let much = u64::from(COPY_WORDS);
        let one = of("Shift", &["lights", "coffee"], much);
        assert_eq!(one, of("Shift", &["lights", "coffee"], much));
        for other in [
            of("Shift", &["lights", "coffee."], much),
            of("Shift", &["lights coffee"], much),
            of("Shift", &["lightscoffee"], much),
            of("Shifts", &["lights", "coffee"], much),
        ] {
            assert_ne!(one, other);
        }
        assert_eq!(of("Shift", &["lights"], much - 1), NO_CONTENT);
    }
}
