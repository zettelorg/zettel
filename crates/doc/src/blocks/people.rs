//! A page for a reader who is told of nobody.

use zettel_api::{Block, Inline};

use super::lines::lines_mut;

/// What stands where somebody was mentioned: the same word as for a person whose name the reader may not
/// know.
const SOMEBODY: &str = "@Someone";

/// Puts a word in the place of every mention in `blocks`. What is left names neither the person nor their
/// account, and is still a sentence.
pub fn without_people(blocks: &mut [Block]) {
    for block in blocks {
        for line in lines_mut(&mut block.content) {
            for inline in line.iter_mut() {
                if let Inline::Mention { .. } = inline {
                    let text = SOMEBODY.to_owned();
                    *inline = Inline::Text {
                        text,
                        marks: Vec::new(),
                    };
                }
            }
        }
    }
}
