//! What stands under a heading, by what the heading says.

use std::fmt;

use zettel_api::{Block, HeadingLevel, Indent, Inline};

use super::excerpt::Excerpt;
use super::fold::is_same;
use super::search::Likeness;
use super::shown::{Reading, as_markdown, level_of, shown_line};
use crate::blocks::placed;
use crate::engine::Tree;
use crate::markdown::Names;

/// The place at the end of what stands under a heading. Only [`section()`] finds one, and it is one of the tree that
/// was asked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    end: usize,
    indent: Indent,
}

impl Section {
    /// The index in the tree before which something is put that is to be the last thing in the section.
    #[must_use]
    pub fn end(&self) -> usize {
        self.end
    }

    /// New blocks as deep as the heading is, such as inside of the same toggle.
    #[must_use]
    pub fn inside(&self, mut blocks: Vec<Block>) -> Vec<Block> {
        for block in &mut blocks {
            let indent = block.indent.get().saturating_add(self.indent.get());
            block.indent = Indent::try_from(indent).unwrap_or(Indent::MAX);
        }
        blocks
    }
}

/// A heading of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingLine {
    pub level: HeadingLevel,
    pub text: Excerpt,
}

/// As it is written in Markdown, but for escapes.
impl fmt::Display for HeadingLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let marker = "#".repeat(usize::from(self.level.number()));
        write!(f, "{marker} {}", self.text)
    }
}

/// The headings of a page that has not the one that was named, in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Headings {
    listed: Vec<HeadingLine>,
    others: usize,
}

impl Headings {
    /// The most that are listed.
    pub const MAX_LISTED: usize = 50;

    fn of(found: &[Heading]) -> Self {
        let line = |heading: &Heading| HeadingLine {
            level: heading.level,
            text: Excerpt::of_line(&heading.text),
        };
        Self {
            listed: found.iter().take(Self::MAX_LISTED).map(line).collect(),
            others: found.len().saturating_sub(Self::MAX_LISTED),
        }
    }

    #[must_use]
    pub fn listed(&self) -> &[HeadingLine] {
        &self.listed
    }

    /// How many there are after those.
    #[must_use]
    pub fn others(&self) -> usize {
        self.others
    }
}

impl fmt::Display for Headings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.listed.is_empty() {
            return f.write_str("The page has no heading.");
        }
        f.write_str("The page has these headings:")?;
        for heading in &self.listed {
            write!(f, "\n{heading}")?;
        }
        match self.others {
            0 => Ok(()),
            others => write!(f, "\nand {others} more"),
        }
    }
}

/// Why there is no place under a heading.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HeadingError {
    #[error("no heading of the page says this. {headings}")]
    Missing { headings: Headings },
    #[error(
        "{found} headings of the page say this, so it is not clear which one is meant. The number of # can tell \
         them apart. Where it is the same, exchange a piece of the section that is meant, for that piece with the new \
         text behind it. {headings}"
    )]
    Ambiguous { found: usize, headings: Headings },
}

/// The end of what stands under the heading that says `heading`: before the next heading of the same or a higher
/// level, or at the end of what the heading is inside of.
///
/// `heading` is all that the heading says, as it is read or as Markdown, with or without the `#`. If several say
/// it, the number of `#` can tell which one is meant. `names` are those that whoever asks can see.
///
/// # Errors
///
/// When there is not exactly one such heading.
pub fn section(tree: &Tree, names: &Names, heading: &str) -> Result<Section, HeadingError> {
    let blocks = placed(tree);
    let headings: Vec<Heading> = blocks
        .iter()
        .enumerate()
        .filter_map(|(index, (_, block))| Heading::of(index, block, names))
        .collect();
    let found = find(&headings, names, heading)?;

    let is_after = |(_, block): &&(usize, Block)| {
        block.indent < found.indent
            || block.indent == found.indent
                && level_of(block).is_some_and(|level| level.number() <= found.level.number())
    };
    let next = blocks.iter().skip(found.index + 1).find(is_after);
    Ok(Section {
        end: next.map_or(tree.children.len(), |(place, _)| *place),
        indent: found.indent,
    })
}

/// A heading of a page, with all that it says.
#[derive(Debug)]
struct Heading {
    /// Among the blocks.
    index: usize,
    indent: Indent,
    level: HeadingLevel,
    text: String,
}

impl Heading {
    fn of(index: usize, block: &Block, names: &Names) -> Option<Self> {
        let level = level_of(block)?;
        let line: &[Inline] = block.content.as_line().map_or(&[], |(_, line)| line);
        Some(Self {
            index,
            indent: block.indent,
            level,
            text: shown_line(line, names).trim().to_owned(),
        })
    }

    fn says(&self, words: &str, how: Likeness) -> bool {
        match how {
            Likeness::Exact => !words.is_empty() && self.text == words,
            Likeness::Lenient => is_same(&self.text, words),
        }
    }
}

fn find<'a>(
    headings: &'a [Heading],
    names: &Names,
    wanted: &str,
) -> Result<&'a Heading, HeadingError> {
    let plain = Reading {
        text: wanted.trim().to_owned(),
        level: None,
    };
    let readings: Vec<Reading> = [plain]
        .into_iter()
        .chain(as_markdown(wanted, names))
        .collect();
    for how in [Likeness::Exact, Likeness::Lenient] {
        for reading in &readings {
            let found = headings.iter().filter(|it| it.says(&reading.text, how));
            let found: Vec<&Heading> = found.collect();
            let is_of_level = |it: &&Heading| reading.level == Some(it.level);
            let of_level: Vec<&Heading> = found.iter().copied().filter(is_of_level).collect();
            match (found.as_slice(), of_level.as_slice()) {
                ([], _) => {}
                ([only], _) | (_, [only]) => return Ok(*only),
                (several, _) => {
                    return Err(HeadingError::Ambiguous {
                        found: several.len(),
                        headings: Headings::of(headings),
                    });
                }
            }
        }
    }
    Err(HeadingError::Missing {
        headings: Headings::of(headings),
    })
}
