//! A piece of a page, as the model reads it.

use std::fmt;

use sha2::{Digest as _, Sha256};

/// What a piece is taken from. Some readers get no comments, so the two are never in one piece and never stored
/// together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PieceOf {
    Text,
    Comment,
}

/// Some of what a page says that belongs together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece<'a> {
    pub(crate) of: PieceOf,
    pub(crate) title: &'a str,
    pub(crate) heading: &'a str,
    pub(crate) lines: Vec<&'a str>,
}

impl<'a> Piece<'a> {
    #[must_use]
    pub fn of(&self) -> PieceOf {
        self.of
    }

    /// How the title of the page begins.
    #[must_use]
    pub fn title(&self) -> &'a str {
        self.title
    }

    /// How the heading above it begins. Empty if there is none.
    #[must_use]
    pub fn heading(&self) -> &'a str {
        self.heading
    }

    /// Its own text, which no other piece has: to show some of it. None for a heading with nothing below it, and for
    /// a page that is only a title.
    #[must_use]
    pub fn lines(&self) -> &[&'a str] {
        &self.lines
    }

    /// All that the model reads: the title, the heading and the text, each on lines of its own.
    #[must_use]
    pub fn said(&self) -> String {
        let above = [self.title, self.heading];
        let above = above.into_iter().filter(|line| !line.is_empty());
        let lines: Vec<&str> = above.chain(self.lines.iter().copied()).collect();
        lines.join("\n")
    }

    /// The same for two pieces that say the same.
    #[must_use]
    pub fn hash(&self) -> PieceHash {
        let hash: [u8; 32] = Sha256::digest(self.said()).into();
        PieceHash(std::array::from_fn(|at| hash[at]))
    }
}

/// Stands for all that a piece says. It is compared only inside of one page, and 16 bytes are enough for that.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PieceHash(pub(crate) [u8; 16]);

impl fmt::Debug for PieceHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", u128::from_be_bytes(self.0))
    }
}
