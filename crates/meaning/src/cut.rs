//! Cutting a page into pieces.

use zettel_text::{Block, BlockKind};

use super::piece::{Piece, PieceOf};
use super::split::{CONTEXT, PIECE, split, weight};

/// The pieces of a page's title and text, in the order of the text. `body` is what the index of words gets, too.
///
/// A page that says nothing but its title is one piece, and one without any word is none. A page of many megabytes
/// is thousands of pieces: they are cut one by one, so whoever wants only some takes only some.
pub fn cut<'a>(
    title: &'a str,
    body: impl IntoIterator<Item = Block<'a>>,
) -> impl Iterator<Item = Piece<'a>> {
    Pieces::new(PieceOf::Text, title, body.into_iter())
}

/// The pieces of one comment on a page of this title. None if the comment says nothing.
pub fn cut_comment<'a>(title: &'a str, said: &'a str) -> impl Iterator<Item = Piece<'a>> {
    let lines = said.lines().map(|text| Block {
        kind: BlockKind::Text,
        text,
    });
    Pieces::new(PieceOf::Comment, title, lines)
}

struct Pieces<'a, B> {
    body: B,
    /// What is left of the line that is being cut.
    rest: &'a str,
    draft: Draft<'a>,
}

enum Step<'a> {
    Heading(&'a str),
    Line(&'a str),
}

impl<'a, B: Iterator<Item = Block<'a>>> Pieces<'a, B> {
    fn new(of: PieceOf, title: &'a str, body: B) -> Self {
        // What does not fit in front of every piece is text of the first ones. So nothing is lost.
        let (title, rest) = split(title.trim(), CONTEXT);
        let unsaid = match of {
            PieceOf::Text if !title.is_empty() => Unsaid::Title,
            PieceOf::Text | PieceOf::Comment => Unsaid::Nothing,
        };
        let draft = Draft {
            piece: Piece {
                of,
                title,
                heading: "",
                lines: Vec::new(),
            },
            weight: 0,
            unsaid,
        };
        Self { body, rest, draft }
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

impl<'a, B: Iterator<Item = Block<'a>>> Iterator for Pieces<'a, B> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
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
    piece: Piece<'a>,
    /// Of its lines.
    weight: usize,
    unsaid: Unsaid,
}

impl<'a> Draft<'a> {
    /// Goes on below another heading.
    fn begin(&mut self, heading: &'a str) -> Option<Piece<'a>> {
        let done = match self.unsaid {
            Unsaid::Title if self.piece.lines.is_empty() => None,
            Unsaid::Nothing | Unsaid::Heading | Unsaid::Title => self.last(),
        };
        self.piece.heading = heading;
        self.unsaid = Unsaid::Heading;
        done
    }

    fn add(&mut self, line: &'a str) -> Option<Piece<'a>> {
        let weight = weight(line);
        let is_full = self.weight + weight > PIECE && !self.piece.lines.is_empty();
        let done = if is_full { self.last() } else { None };
        self.piece.lines.push(line);
        self.weight += weight;
        done
    }

    /// The piece as it is, if it says something new.
    fn last(&mut self) -> Option<Piece<'a>> {
        if self.piece.lines.is_empty() && self.unsaid == Unsaid::Nothing {
            return None;
        }
        self.unsaid = Unsaid::Nothing;
        self.weight = 0;
        let lines = std::mem::take(&mut self.piece.lines);
        Some(Piece {
            lines,
            ..self.piece.clone()
        })
    }
}
