//! `%%comments%%`, which a page of Obsidian does not show. They are taken out of the text before it is read, because one can
//! go on over several paragraphs.
//!
//! **No visible text is ever lost.** "100%% of it" says it once more a few paragraphs later, and nobody means a comment. So two
//! signs are one only if that is certain: they are in one paragraph, or the second one ends its line, and no third one makes
//! another reading possible. Where it is not certain the signs and what is between them stay, and are counted.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};

use super::Dialect;

const SIGN: &str = "%%";

/// How often a text is looked through: a comment can hide the end of some code, and then what comes after that is none.
const ROUNDS: usize = 3;

/// Code or a formula, in which a sign is only itself, unless a comment is open where it begins.
struct Literal {
    at: Range<usize>,
    /// Its end is missing, so it goes on to the end of the text.
    is_open: bool,
    is_block: bool,
}

/// What matters of a text to find the comments in it.
#[derive(Default)]
struct Shape {
    /// Sorted.
    literal: Vec<Literal>,
    /// Where a paragraph or anything else like it begins, sorted.
    begins: Vec<usize>,
}

impl Shape {
    fn of(markdown: &str) -> Self {
        let mut shape = Self::default();
        let end = markdown.trim_end().len();
        for (event, at) in Parser::new_ext(markdown, Dialect::Obsidian.options()).into_offset_iter()
        {
            match event {
                Event::Start(Tag::CodeBlock(kind)) => {
                    shape.begins.push(at.start);
                    let code = markdown.get(at.clone()).unwrap_or_default().trim_end();
                    let last = code.rsplit_once('\n').map_or("", |(_, last)| last);
                    let last = last.get(containers(last)..).unwrap_or_default();
                    let is_closed = last.starts_with("```") || last.starts_with("~~~");
                    let is_open = kind.is_fenced() && at.end >= end && !is_closed;
                    shape.literal.push(Literal {
                        at,
                        is_open,
                        is_block: true,
                    });
                }
                Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {
                    shape.literal.push(Literal {
                        at,
                        is_open: false,
                        is_block: false,
                    });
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

    fn are_together(&self, from: usize, to: usize) -> bool {
        let next = self.begins.partition_point(|begin| *begin <= from);
        self.begins.get(next).is_none_or(|begin| to < *begin)
    }

    fn literal(&self, at: usize) -> Option<&Literal> {
        let next = self.literal.partition_point(|it| it.at.end <= at);
        self.literal.get(next).filter(|it| it.at.start <= at)
    }
}

/// A sign, and what stands around it in its line.
#[derive(Clone, Copy)]
struct Sign {
    at: usize,
    line: usize,
    /// Nothing is before it but the signs of quotes and lists.
    begins: bool,
    /// Nothing is behind it.
    ends: bool,
    /// It stands behind a number: so much of something.
    is_percent: bool,
    /// Right behind a letter.
    after_word: bool,
}

/// How much of a line only says in which quote or list it is.
fn containers(line: &str) -> usize {
    let mut rest = line;
    loop {
        rest = rest.trim_start();
        let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let marker = if digits.len() < rest.len() {
            digits.strip_prefix(['.', ')'])
        } else {
            rest.strip_prefix(['-', '*', '+'])
        };
        let inner = marker.filter(|inner| inner.starts_with(char::is_whitespace));
        match inner.or_else(|| rest.strip_prefix('>')) {
            Some(inner) => rest = inner,
            None => return line.len() - rest.len(),
        }
    }
}

fn signs(markdown: &str) -> Vec<Sign> {
    let (mut signs, mut start) = (Vec::new(), 0);
    for (number, line) in markdown.split_inclusive('\n').enumerate() {
        let text = line.trim_end();
        let first = if text.contains(SIGN) {
            containers(line)
        } else {
            0
        };
        for (at, _) in text.match_indices(SIGN) {
            let (before, from) = text.split_at(at);
            let last = before.trim_end().chars().next_back();
            let begins = at == first;
            signs.push(Sign {
                at: start + at,
                line: number,
                begins,
                ends: from.len() == SIGN.len(),
                is_percent: !begins && last.is_some_and(char::is_numeric),
                after_word: !begins && before.ends_with(char::is_alphanumeric),
            });
        }
        start += line.len();
    }
    signs
}

impl Sign {
    fn is_alone(self) -> bool {
        self.begins && self.ends
    }

    fn can_open(self) -> bool {
        !self.is_percent && !self.after_word
    }

    fn can_close(self, open: Self, shape: &Shape) -> bool {
        let is_together = shape.are_together(open.at, self.at);
        self.is_alone()
            || is_together && self.line == open.line
            || (is_together || self.ends) && !self.is_percent
    }

    /// Whether it is only a part of code or of a formula.
    fn is_itself(self, open: Option<Self>, (shape, end): (&Shape, usize)) -> bool {
        let Some(literal) = shape.literal(self.at) else {
            return false;
        };
        // The comment that ends here has hidden where it begins.
        if literal.at.start < end {
            return false;
        }
        let Some(open) = open.filter(|open| open.at < literal.at.start) else {
            return true;
        };
        match literal.is_block {
            true => !(literal.is_open && self.is_alone()),
            false => !shape.are_together(open.at, self.at),
        }
    }
}

/// The comments of a text while they are looked for.
#[derive(Default)]
struct Found {
    /// Each in one paragraph, or over several.
    comments: Vec<(Range<usize>, bool)>,
    unclear: usize,
    /// A sign has no partner, so nobody knows whether each of the others has the right one.
    is_broken: bool,
}

impl Found {
    fn of(markdown: &str) -> Self {
        let shape = Shape::of(markdown);
        let mut found = Self::default();
        let mut open: Option<Sign> = None;
        for sign in signs(markdown) {
            let end = found.comments.last().map_or(0, |(at, _)| at.end);
            if sign.is_itself(open, (&shape, end)) {
                continue;
            }
            open = match open {
                Some(from) => found.goes_on(from, sign, &shape),
                None => found.begins(sign),
            };
        }
        if open.is_some() {
            found.stray();
        }
        if found.is_broken {
            let before = found.comments.len();
            found.comments.retain(|(_, is_together)| *is_together);
            found.unclear += 2 * (before - found.comments.len());
        }
        found
    }

    /// Which sign is open after this one, if none was.
    fn begins(&mut self, sign: Sign) -> Option<Sign> {
        if sign.can_open() {
            return Some(sign);
        }
        if !sign.is_percent {
            self.unclear += 1;
        }
        None
    }

    /// The same if `open` was.
    fn goes_on(&mut self, open: Sign, sign: Sign, shape: &Shape) -> Option<Sign> {
        if sign.can_close(open, shape) {
            let at = open.at..sign.at + SIGN.len();
            let is_together = shape.are_together(open.at, sign.at);
            self.comments.push((at, is_together));
            return None;
        }
        if sign.is_percent {
            return Some(open);
        }
        self.stray();
        self.begins(sign)
    }

    fn stray(&mut self) {
        self.is_broken = true;
        self.unclear += 1;
    }
}

/// A text without its comments.
pub(super) struct Shown<'a> {
    pub(super) text: Cow<'a, str>,
    /// How many comments there were.
    pub(super) comments: usize,
    /// How many signs are still there, because nobody can say what they mean.
    pub(super) unclear: usize,
}

pub(super) fn without(markdown: &str) -> Shown<'_> {
    let mut shown = Shown {
        text: Cow::Borrowed(markdown),
        comments: 0,
        unclear: 0,
    };
    for _ in 0..ROUNDS {
        if !shown.text.contains(SIGN) {
            shown.unclear = 0;
            break;
        }
        let found = Found::of(&shown.text);
        shown.unclear = found.unclear;
        if found.comments.is_empty() {
            break;
        }
        shown.comments += found.comments.len();
        let (mut text, mut end) = (String::new(), 0);
        for (at, _) in found.comments {
            text.push_str(shown.text.get(end..at.start).unwrap_or_default());
            end = at.end;
        }
        text.push_str(shown.text.get(end..).unwrap_or_default());
        shown.text = Cow::Owned(text);
    }
    shown
}
