//! What stands under a heading, by what the heading says.

use std::fmt;
use std::ops::Range;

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
    pub const MAX_LISTED: usize = MOST_HEADINGS;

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
    /// What else there is to do depends on what the heading was named for, so whoever asked for the place says it.
    #[error(
        "{found} headings of the page say this, so it is not clear which one is meant. The number of # can tell \
         them apart. {headings}"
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
    let (places, blocks): (Vec<usize>, Vec<Block>) = placed(tree).into_iter().unzip();
    let Stretch(blocks_of_it) = under(&blocks, names, heading)?;
    let indent = blocks.get(blocks_of_it.start).map(|block| block.indent);
    let next = places.get(blocks_of_it.end);
    Ok(Section {
        end: next.copied().unwrap_or(tree.children.len()),
        indent: indent.unwrap_or(Indent::MIN),
    })
}

/// A heading and all that stands under it, among the blocks of a page. Only [`under()`] finds one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stretch(Range<usize>);

impl Stretch {
    pub(crate) fn has(&self, block: usize) -> bool {
        self.0.contains(&block)
    }

    /// Its blocks among those that it was found in.
    #[must_use]
    pub fn of<'a>(&self, blocks: &'a [Block]) -> &'a [Block] {
        blocks.get(self.0.clone()).unwrap_or_default()
    }
}

/// The same for somebody who reads it: the heading with everything up to the place that [`section()`] finds.
///
/// # Errors
///
/// As [`section()`].
pub fn under(blocks: &[Block], names: &Names, heading: &str) -> Result<Stretch, HeadingError> {
    let headings = all_of(blocks, names);
    let found = find(&headings, names, heading)?;
    let is_after = |block: &Block| {
        block.indent < found.indent
            || block.indent == found.indent
                && level_of(block).is_some_and(|level| level.number() <= found.level.number())
    };
    let begin = found.index + 1;
    let length = blocks.iter().skip(begin).position(is_after);
    let end = length.map_or(blocks.len(), |length| begin + length);
    Ok(Stretch(found.index..end))
}

/// The most headings that anybody is told of at once: by [`headings()`], and by a refusal.
pub const MOST_HEADINGS: usize = 100;

/// What there is to ask for with [`under()`]: the headings of some blocks in their order, each with its `#`. If there are more
/// than [`MOST_HEADINGS`], those of the highest levels are there.
///
/// Each finds itself, but for one of several that are alike. So one without a word is left out, and so is one that is longer
/// than a line which is shown whole.
#[must_use]
pub fn headings(blocks: &[Block], names: &Names) -> Vec<String> {
    let mut all = all_of(blocks, names);
    all.retain(|heading| {
        !heading.text.is_empty() && heading.text.chars().count() <= Excerpt::MAX_CHARS
    });
    all.sort_by_key(|heading| heading.level.number());
    all.truncate(MOST_HEADINGS);
    all.sort_by_key(|heading| heading.index);
    let line = |heading: Heading| {
        let marker = "#".repeat(heading.level.number().into());
        // The line of the page can have ends of lines in it.
        let words: Vec<&str> = heading.text.split('\n').collect();
        format!("{marker} {}", words.join(" "))
    };
    all.into_iter().map(line).collect()
}

fn all_of(blocks: &[Block], names: &Names) -> Vec<Heading> {
    let blocks = blocks.iter().enumerate();
    let headings = blocks.filter_map(|(index, block)| Heading::of(index, block, names));
    headings.collect()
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
    // Last, the words behind the `#` to the letter: a list of the headings has them so, whatever they mean in Markdown.
    let readings: Vec<Reading> = [plain]
        .into_iter()
        .chain(as_markdown(wanted, names))
        .chain(behind_marker(wanted))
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

/// `None` for words without a `#` in front of them.
fn behind_marker(wanted: &str) -> Option<Reading> {
    let wanted = wanted.trim();
    let text = wanted.trim_start_matches('#');
    let marker = wanted.len() - text.len();
    let mut levels = [HeadingLevel::One, HeadingLevel::Two, HeadingLevel::Three].into_iter();
    let level = levels.find(|level| usize::from(level.number()) == marker)?;
    let text = text.strip_prefix(' ')?.trim().to_owned();
    Some(Reading {
        text,
        level: Some(level),
    })
}
