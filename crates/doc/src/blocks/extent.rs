//! How much of a page a change is about, in numbers that say something to a person.

use zettel_api::Block;

use super::SearchText;
use super::align::{align, comparable};
use super::difference::{Unit, difference};
use super::outline::canonical;

/// How a page differs from another version of it. Each block is counted once at most: one that has moved
/// and is different counts as changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Extent {
    /// How many there were.
    pub blocks: usize,
    pub changed: usize,
    pub moved: usize,
    pub gone: usize,
    pub new: usize,
    /// The characters of the old text that are not in the new one, from changed blocks and from those that
    /// are gone. Titles of pages and names of people do not count: they are not a part of the text.
    pub letters_gone: usize,
}

impl Extent {
    /// Blocks belong together as for [`replace()`](super::replace()).
    #[must_use]
    pub fn between(have: &[Block], want: &[Block]) -> Self {
        let (have, want) = (canonical(have), canonical(want));
        let found = align(&have, &want, |_| true);
        let mut extent = Self {
            blocks: have.len(),
            ..Self::default()
        };
        let mut is_gone = vec![true; have.len()];
        let mut stays = vec![false; want.len()];
        for pair in &found.stay {
            stays[pair.want] = true;
        }
        for (index, partner) in found.partner.iter().enumerate() {
            let Some(partner) = *partner else {
                extent.new += 1;
                continue;
            };
            is_gone[partner] = false;
            let (before, after) = (&have[partner], &want[index]);
            if !is_same(before, after) {
                extent.changed += 1;
                extent.letters_gone += letters_gone(before, after);
            } else if !stays[index] {
                extent.moved += 1;
            }
        }
        for (block, _) in have.iter().zip(is_gone).filter(|(_, is_gone)| *is_gone) {
            extent.gone += 1;
            extent.letters_gone += letters(block).len();
        }
        extent
    }
}

fn is_same(have: &Block, want: &Block) -> bool {
    have.indent == want.indent && comparable(&have.content) == comparable(&want.content)
}

fn letters(block: &Block) -> Vec<Unit> {
    let text = SearchText::of(std::slice::from_ref(block));
    text.lines()
        .flat_map(|line| line.text.chars())
        .map(|letter| (letter, 0))
        .collect()
}

fn letters_gone(have: &Block, want: &Block) -> usize {
    let gaps = difference(&letters(have), &letters(want));
    gaps.into_iter().map(|gap| gap.have.len()).sum()
}
