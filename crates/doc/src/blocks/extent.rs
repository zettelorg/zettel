//! How much of a page a change is about, in numbers that say something to a person.

use std::collections::BTreeSet;

use zettel_api::{Block, BlockContent, Inline, Mark, PageId};

use super::align::{align, comparable};
use super::difference::{Unit, difference};
use super::lines::lines;
use super::outline::canonical;
use super::write::threads;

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
    /// Comments of the old text that are nowhere in the new one.
    pub comments_gone: usize,
    /// Blocks in which something that led somewhere now leads somewhere else. The words can be the same.
    pub led_elsewhere: usize,
}

impl Extent {
    /// Blocks belong together as for [`replace()`](super::replace()).
    #[must_use]
    pub fn between(have: &[Block], want: &[Block]) -> Self {
        let (have, want) = (canonical(have), canonical(want));
        let found = align(&have, &want, |_| true);
        let mut extent = Self {
            blocks: have.len(),
            comments_gone: threads(&have).difference(&threads(&want)).count(),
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
                extent.led_elsewhere += usize::from(leads_elsewhere(before, after));
            } else if !stays[index] {
                extent.moved += 1;
            }
        }
        for (block, _) in have.iter().zip(is_gone).filter(|(_, is_gone)| *is_gone) {
            extent.gone += 1;
            extent.letters_gone += letters(&block.content).count();
        }
        extent
    }
}

fn is_same(have: &Block, want: &Block) -> bool {
    have.indent == want.indent && comparable(&have.content) == comparable(&want.content)
}

/// What somebody has written in a block: its lines, code, the description of a picture, the name of a file.
fn letters(content: &BlockContent) -> impl Iterator<Item = Unit> {
    let own = match content {
        BlockContent::Code { text, .. }
        | BlockContent::Unsupported { text, .. }
        | BlockContent::Image { alt: text, .. }
        | BlockContent::File { name: text, .. } => text.as_str(),
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Divider
        | BlockContent::Table { .. }
        | BlockContent::PageLink { .. } => "",
    };
    let of_lines = lines(content)
        .into_iter()
        .flatten()
        .map(|inline| match inline {
            Inline::Text { text, .. } => text.as_str(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "",
        });
    let texts = of_lines.chain(std::iter::once(own));
    texts.flat_map(str::chars).map(|letter| (letter, 0))
}

/// Whether a target is gone and another one is new. One that only goes takes its words along, or is a link less.
fn leads_elsewhere(have: &Block, want: &Block) -> bool {
    let (have, want) = (targets(&have.content), targets(&want.content));
    have.difference(&want).next().is_some() && want.difference(&have).next().is_some()
}

/// Everything in a block that one can click on.
fn targets(content: &BlockContent) -> BTreeSet<String> {
    let mut targets = BTreeSet::new();
    let page = |page: &PageId| page.0.to_string();
    if let BlockContent::PageLink { page_id } = content {
        targets.insert(page(page_id));
    }
    for inline in lines(content).into_iter().flatten() {
        match inline {
            Inline::Text { marks, .. } => {
                let href = marks.iter().filter_map(|mark| match mark {
                    Mark::Link { href } => Some(href.as_str().to_owned()),
                    Mark::Bold
                    | Mark::Italic
                    | Mark::Underline
                    | Mark::Strike
                    | Mark::Code
                    | Mark::Color { .. }
                    | Mark::Comment { .. } => None,
                });
                targets.extend(href);
            }
            Inline::PageLink { page_id } => {
                targets.insert(page(page_id));
            }
            Inline::LineBreak | Inline::Mention { .. } => {}
        }
    }
    targets
}

fn letters_gone(have: &Block, want: &Block) -> usize {
    let gaps = difference(
        &letters(&have.content).collect::<Vec<_>>(),
        &letters(&want.content).collect::<Vec<_>>(),
    );
    gaps.into_iter().map(|gap| gap.have.len()).sum()
}
