//! Cutting a page into pieces.

use std::marker::PhantomData;

use zettel_text::{Block, BlockKind};

use super::piece::{Kind, OfComments, OfText, Piece};
use super::split::{CONTEXT, PIECE, split, weight};

/// The pieces of a page's title and text, in the order of the text. `body` is what the index of words gets, too.
///
/// A page that says nothing but its title is one piece, and one without any word is none. A page of many megabytes
/// is thousands of pieces: they are cut one by one, so whoever wants only some takes only some.
pub fn cut<'a>(
    title: &'a str,
    body: impl IntoIterator<Item = Block<'a>>,
) -> impl Iterator<Item = Piece<'a, OfText>> {
    // What does not fit in front of every piece is text of the first ones. So nothing is lost.
    let (title, rest) = split(title.trim(), CONTEXT);
    let unsaid = if title.is_empty() {
        Unsaid::Nothing
    } else {
        Unsaid::Title
    };
    Pieces::new((title, unsaid), rest, body.into_iter())
}

/// The pieces of one comment on a page of this title. None if the comment says nothing.
pub fn cut_comment<'a>(
    title: &'a str,
    said: &'a str,
) -> impl Iterator<Item = Piece<'a, OfComments>> {
    let lines = said.lines().map(|text| Block {
        kind: BlockKind::Text,
        text,
    });
    // The rest of the title is in the pieces of the text. Here it would be something that somebody has said.
    let (title, _) = split(title.trim(), CONTEXT);
    Pieces::new((title, Unsaid::Nothing), "", lines)
}

struct Pieces<'a, K, B> {
    body: B,
    /// What is left of the line that is being cut.
    rest: &'a str,
    draft: Draft<'a>,
    kind: PhantomData<K>,
}

enum Step<'a> {
    Heading(&'a str),
    Line(&'a str),
}

impl<'a, K: Kind, B: Iterator<Item = Block<'a>>> Pieces<'a, K, B> {
    fn new((title, unsaid): (&'a str, Unsaid), rest: &'a str, body: B) -> Self {
        Self {
            body,
            rest,
            draft: Draft {
                title,
                heading: "",
                lines: Vec::new(),
                weight: 0,
                unsaid,
            },
            kind: PhantomData,
        }
    }

    fn step(&mut self) -> Option<Step<'a>> {
        while self.rest.is_empty() {
            let block = self.body.next()?;
            let text = block.text.trim();
            match block.kind {
                BlockKind::Heading if !text.is_empty() => return Some(Step::Heading(text)),
                // What somebody has said is in pieces of its own, and a tag is no text.
                BlockKind::Heading | BlockKind::Tag | BlockKind::Comment => {}
                BlockKind::Text => self.rest = text,
            }
        }
        let (line, rest) = split(self.rest, PIECE);
        self.rest = rest;
        Some(Step::Line(line))
    }
}

impl<'a, K: Kind, B: Iterator<Item = Block<'a>>> Iterator for Pieces<'a, K, B> {
    type Item = Piece<'a, K>;

    fn next(&mut self) -> Option<Piece<'a, K>> {
        while let Some(step) = self.step() {
            let done = match step {
                Step::Heading(text) => {
                    let (heading, rest) = split(text, CONTEXT);
                    self.rest = rest;
                    self.draft.begin(heading)
                }
                Step::Line(line) => self.draft.add(line),
            };
            if done.is_some() {
                return done;
            }
        }
        self.draft.last()
    }
}

/// What no piece has said yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsaid {
    Nothing,
    Heading,
    /// The title, which gets a piece only if the page has no other.
    Title,
}

/// The piece that is being put together.
struct Draft<'a> {
    title: &'a str,
    heading: &'a str,
    lines: Vec<&'a str>,
    /// Of its lines.
    weight: usize,
    unsaid: Unsaid,
}

impl<'a> Draft<'a> {
    /// Goes on below another heading.
    fn begin<K: Kind>(&mut self, heading: &'a str) -> Option<Piece<'a, K>> {
        let done = match self.unsaid {
            Unsaid::Title if self.lines.is_empty() => None,
            Unsaid::Nothing | Unsaid::Heading | Unsaid::Title => self.last(),
        };
        self.heading = heading;
        self.unsaid = Unsaid::Heading;
        done
    }

    fn add<K: Kind>(&mut self, line: &'a str) -> Option<Piece<'a, K>> {
        let weight = weight(line);
        let is_full = self.weight + weight > PIECE && !self.lines.is_empty();
        let done = if is_full { self.last() } else { None };
        self.lines.push(line);
        self.weight += weight;
        done
    }

    /// The piece as it is, if it says something new.
    fn last<K: Kind>(&mut self) -> Option<Piece<'a, K>> {
        if self.lines.is_empty() && self.unsaid == Unsaid::Nothing {
            return None;
        }
        self.unsaid = Unsaid::Nothing;
        self.weight = 0;
        let lines = std::mem::take(&mut self.lines);
        Some(Piece::new(self.title, self.heading, lines))
    }
}
