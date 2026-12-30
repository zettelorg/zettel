//! What a line shows to somebody who reads it.

use std::borrow::Cow;

use zettel_api::{Block, BlockContent, HeadingLevel, Inline};

use crate::blocks::lines;
use crate::markdown::{Names, parse};

/// A piece of a line as it is read: a person and a page by the names that they have for the reader.
pub(super) fn shown<'a>(inline: &'a Inline, names: &'a Names) -> Cow<'a, str> {
    match inline {
        Inline::Text { text, .. } => text.into(),
        Inline::LineBreak => "\n".into(),
        Inline::Mention { user_id, .. } => format!("@{}", names.person(*user_id)).into(),
        Inline::PageLink { page_id } => names.page(*page_id).into(),
    }
}

pub(super) fn shown_line(line: &[Inline], names: &Names) -> String {
    line.iter().map(|inline| shown(inline, names)).collect()
}

/// What somebody means who gives one line of a page as Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reading {
    pub(super) text: String,
    /// The level, if it is written as a heading.
    pub(super) level: Option<HeadingLevel>,
}

/// `None` for Markdown that is not one line with text, or too long to be read.
pub(super) fn as_markdown(words: &str, names: &Names) -> Option<Reading> {
    let blocks = parse(words, names).ok()?.blocks;
    let [block] = blocks.as_slice() else {
        return None;
    };
    let [line] = lines(&block.content)[..] else {
        return None;
    };
    let text = shown_line(line, names).trim().to_owned();
    let level = level_of(block);
    (!text.is_empty()).then_some(Reading { text, level })
}

/// `None` for a block that is no heading.
pub(super) fn level_of(block: &Block) -> Option<HeadingLevel> {
    let BlockContent::Heading { level, .. } = &block.content else {
        return None;
    };
    Some(*level)
}
