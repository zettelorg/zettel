//! A piece of a page, as the model reads it.

use std::fmt;
use std::hash::Hash;
use std::marker::PhantomData;

use sha2::{Digest as _, Sha256};

use super::split::{split_in_half, weight};

/// What a piece is taken from: [`OfText`] or [`OfComments`]. Some readers get no comments, so the two are types of their
/// own from the cut to the column of the database, and nothing that is made of the one can be put with the other.
pub trait Kind: Copy + fmt::Debug + Eq + Hash + Send + Sync + 'static {
    /// Stands in front of what is stored, so that a column cannot be taken for the other one.
    const STORED: u8;
}

/// Of the title and the text of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfText {}

/// Of what people say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfComments {}

impl Kind for OfText {
    const STORED: u8 = 1;
}

impl Kind for OfComments {
    const STORED: u8 = 2;
}

/// Some of what a page says that belongs together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece<'a, K> {
    title: &'a str,
    heading: &'a str,
    lines: Vec<&'a str>,
    kind: PhantomData<K>,
}

impl<'a, K: Kind> Piece<'a, K> {
    pub(crate) fn new(title: &'a str, heading: &'a str, lines: Vec<&'a str>) -> Self {
        Self {
            title,
            heading,
            lines,
            kind: PhantomData,
        }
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
    pub fn said(&self) -> Said {
        let above = [self.title, self.heading];
        let above: Vec<&str> = above.into_iter().filter(|line| !line.is_empty()).collect();
        Said {
            above: above.join("\n"),
            text: self.lines.join("\n"),
        }
    }

    /// The same for two pieces that say the same.
    #[must_use]
    pub fn hash(&self) -> PieceHash<K> {
        let hash: [u8; 32] = Sha256::digest(self.said().to_string()).into();
        PieceHash(std::array::from_fn(|at| hash[at]), PhantomData)
    }
}

/// All that a model reads of a piece. Only a [`Piece`] makes one, so nothing else becomes a passage.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Said {
    /// The title and the heading, which other pieces have as well.
    above: String,
    text: String,
}

impl Said {
    /// About how much a model has to read for it, in the units in which pages are cut: a letter of most alphabets is one, and
    /// what takes a model about as many steps as a short word is two.
    #[must_use]
    pub fn weight(&self) -> usize {
        let lines = self.above.lines().chain(self.text.lines());
        lines.map(weight).sum()
    }

    /// Two that say the same together, for a model that cannot read all of this at once. `None` if there is nothing left to
    /// divide.
    #[must_use]
    pub fn divided(&self) -> Option<[Self; 2]> {
        let part = |above: &str, text: &str| Self {
            above: above.to_owned(),
            text: text.to_owned(),
        };
        // A heading with nothing below it, or a title alone: a half without a word would get numbers that mean nothing.
        if self.text.is_empty() {
            let (first, rest) = split_in_half(&self.above)?;
            return Some([part("", first), part("", rest)]);
        }
        let halves = split_in_half(&self.text);
        // What stands above is of use only beside a text that is longer.
        let is_much = self.above.len() >= self.text.len() || halves.is_none();
        if !self.above.is_empty() && is_much {
            return Some([part("", &self.above), part("", &self.text)]);
        }
        let (first, rest) = halves?;
        Some([part(&self.above, first), part(&self.above, rest)])
    }
}

/// As a model reads it.
impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.above)?;
        if !self.above.is_empty() && !self.text.is_empty() {
            f.write_str("\n")?;
        }
        f.write_str(&self.text)
    }
}

/// It is what somebody has written, and that is in no log.
impl fmt::Debug for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Said({} bytes)", self.above.len() + self.text.len())
    }
}

/// Stands for all that a piece says. It is compared inside of one page, to find a piece again, and between the pages that one
/// search finds near, to show one of several copies. 16 bytes are enough for both.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PieceHash<K>([u8; 16], PhantomData<K>);

impl<K> PieceHash<K> {
    pub(crate) fn stored(self) -> [u8; 16] {
        self.0
    }

    pub(crate) fn from_stored(stored: [u8; 16]) -> Self {
        Self(stored, PhantomData)
    }
}

impl<K> fmt::Debug for PieceHash<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", u128::from_be_bytes(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// Divides until every part has so many characters at most.
    fn divide(said: Said, most: usize, into: &mut Vec<Said>) {
        if said.to_string().chars().count() <= most {
            return into.push(said);
        }
        let parts = said.divided().unwrap();
        for part in parts {
            divide(part, most, into);
        }
    }

    #[test]
    fn whatever_is_divided_says_the_same_together() {
        let long = "ab ".repeat(60);
        let long = long.trim();
        for (title, heading, lines) in [
            ("Title", "Heading", vec!["One two three.", "Four", "five"]),
            (long, long, vec!["short"]),
            (long, "", vec![]),
            ("T", "", vec![long, "\u{7ca}\u{7cb}\u{7cc}"]),
            ("", "", vec!["🎉🎉🎉🎉🎉🎉"]),
        ] {
            let said = Piece::<OfText>::new(title, heading, lines.clone()).said();
            for most in [1, 7, 40] {
                let mut parts = Vec::new();
                divide(said.clone(), most, &mut parts);
                assert!(parts.iter().all(|part| !part.to_string().is_empty()));
                let text: String = parts.iter().map(|part| part.text.as_str()).collect();
                let mut text = text.chars();
                let is_there = letters(&lines.concat())
                    .chars()
                    .all(|c| text.any(|it| it == c));
                assert!(is_there, "{most}");
                let all: String = parts.iter().map(Said::to_string).collect();
                assert!(letters(&all).contains(&letters(title)) || most < title.len());
            }
        }
        assert_eq!(
            Piece::<OfText>::new("", "", vec!["x"]).said().divided(),
            None
        );
    }
}
