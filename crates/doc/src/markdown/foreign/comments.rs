//! `%%comments%%`, which a page of Obsidian does not show. They are taken out of the text before it is read, because one can
//! go on over several paragraphs.
//!
//! Two signs are a comment only if somebody can have meant one: "100%% of it" says it once more a few paragraphs later. So one
//! in the middle of a line ends in its own paragraph, and only one that begins a line can go on over several.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};

use super::Dialect;

const SIGN: &str = "%%";

/// What matters of a text to find the comments in it.
#[derive(Default)]
struct Shape {
    /// Code and formulas, in which such a sign is only itself.
    literal: Vec<Range<usize>>,
    /// Where a paragraph or anything else like it begins, sorted.
    begins: Vec<usize>,
}

impl Shape {
    fn of(markdown: &str) -> Self {
        let mut shape = Self::default();
        for (event, at) in Parser::new_ext(markdown, Dialect::Obsidian.options()).into_offset_iter()
        {
            match event {
                Event::Start(Tag::CodeBlock(_)) => {
                    shape.begins.push(at.start);
                    shape.literal.push(at);
                }
                Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {
                    shape.literal.push(at);
                }
                Event::Start(
                    Tag::Strong
                    | Tag::Emphasis
                    | Tag::Strikethrough
                    | Tag::Superscript
                    | Tag::Subscript
                    | Tag::Link { .. }
                    | Tag::Image { .. },
                ) => {}
                Event::Start(_) | Event::Rule => shape.begins.push(at.start),
                Event::End(_)
                | Event::Text(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::FootnoteReference(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::TaskListMarker(_) => {}
            }
        }
        shape.begins.sort_unstable();
        shape
    }

    /// The signs that are no part of code or of a formula.
    fn signs(&self, markdown: &str) -> Vec<usize> {
        let mut literal = self.literal.iter().peekable();
        let signs = markdown.match_indices(SIGN).map(|(at, _)| at);
        let signs = signs.filter(|at| {
            while literal.next_if(|literal| literal.end <= *at).is_some() {}
            literal.peek().is_none_or(|literal| *at < literal.start)
        });
        signs.collect()
    }

    fn are_together(&self, from: usize, to: usize) -> bool {
        let next = self.begins.partition_point(|begin| *begin <= from);
        self.begins.get(next).is_none_or(|begin| to < *begin)
    }
}

fn begins_line(markdown: &str, at: usize) -> bool {
    let before = markdown.get(..at).unwrap_or_default();
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.chars().all(char::is_whitespace)
}

/// The text without its comments, and how many there were. A sign that has no other one after it is text.
pub(super) fn without(markdown: &str) -> (Cow<'_, str>, usize) {
    if !markdown.contains(SIGN) {
        return (Cow::Borrowed(markdown), 0);
    }
    let shape = Shape::of(markdown);
    let mut signs = shape.signs(markdown).into_iter().peekable();
    let (mut text, mut end, mut comments) = (String::new(), 0, 0);
    while let Some(from) = signs.next() {
        let ends = |to: &usize| begins_line(markdown, from) || shape.are_together(from, *to);
        let Some(to) = signs.next_if(ends) else {
            continue;
        };
        text.push_str(markdown.get(end..from).unwrap_or_default());
        end = to + SIGN.len();
        comments += 1;
    }
    text.push_str(markdown.get(end..).unwrap_or_default());
    (Cow::Owned(text), comments)
}
