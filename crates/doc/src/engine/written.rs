//! Text that this engine has written, by the clocks it wrote it under.
//!
//! A block can be found by its name, but anybody can give a block of theirs the same one. What has a
//! clock is the very thing.

use std::collections::BTreeMap;
use std::ops::Range;

use super::client::ClientId;
use super::lib0::write_uint;
use super::update::{Holds, Id, Place, Section, scan};

/// A text that an edit has written as the only thing in a new element at the top of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// The engine that wrote it.
    pub client: ClientId,
    /// The clocks of the characters, as UTF-16 units from the first to the last.
    pub letters: Range<u64>,
    /// The clocks of the element and of the text in it.
    pub(super) element: u64,
    pub(super) text: u64,
}

impl Written {
    pub(super) fn element(&self) -> Id {
        Id {
            client: self.client.get(),
            clock: self.element,
        }
    }

    /// The bytes that delete these letters, or all of it.
    pub(super) fn deletion(&self, letters: &[Range<u64>], is_all: bool) -> Vec<u8> {
        let mut ranges = letters.to_vec();
        if is_all {
            ranges.extend([self.element, self.text].map(|clock| clock..clock + 1));
        }
        // No structs. One client, with so many deleted ranges.
        let mut update = vec![0, 1];
        write_uint(&mut update, self.client.get());
        write_uint(&mut update, ranges.len() as u64);
        for range in ranges {
            write_uint(&mut update, range.start);
            write_uint(&mut update, range.end - range.start);
        }
        update
    }
}

/// The texts that an update of an engine has written, in the order in which it wrote them, which is the
/// one of the edit: see [`Written`]. An update of anybody else is nothing to ask about.
#[must_use]
pub fn written(update: &[u8]) -> Vec<Written> {
    let Ok(found) = scan(update, usize::MAX) else {
        return Vec::new();
    };
    // Which element each text is in, and then which text the letters are in.
    let mut elements = BTreeMap::new();
    let mut written = Vec::new();
    for (id, step) in found.sections.iter().flat_map(Section::steps) {
        match (step.holds, step.place) {
            (Holds::TextNode, Place::In(element)) => {
                elements.insert(id, element);
            }
            (Holds::Text(_), Place::In(text)) => {
                let element = elements.get(&text);
                let client = ClientId::new(id.client);
                written.extend(element.zip(client).map(|(element, client)| Written {
                    client,
                    letters: id.clock..id.clock + step.len,
                    element: element.clock,
                    text: text.clock,
                }));
            }
            _ => {}
        }
    }
    written
}
