//! All that is read of a page.

use zettel_text::Block;

use super::cut::{cut, cut_comment};
use super::passages::Passages;
use super::piece::{Kind, OfComments, OfText, Piece, PieceHash, Said};

/// The most pieces of one page: its text to about the 55,000th character, and then its comments, the newest first, as
/// far as there is room. A page of many megabytes would take a server an hour otherwise, while all others wait.
pub const MOST_PIECES: usize = 64;
/// So many characters of a text have every piece of it that counts. A piece has 900 of them at most, fewer line ends, and a
/// heading that is cut.
pub const MOST_CHARACTERS: usize = MOST_PIECES * 2_000;

/// A piece of a page that can be kept while a model reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutPiece<K> {
    pub hash: PieceHash<K>,
    pub said: Said,
}

/// The pieces of a page that are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutPage {
    pub text: Vec<CutPiece<OfText>>,
    pub comments: Vec<CutPiece<OfComments>>,
}

fn keep<K: Kind>(piece: &Piece<'_, K>) -> CutPiece<K> {
    CutPiece {
        hash: piece.hash(),
        said: piece.said(),
    }
}

/// The pieces of a page that are read, at most [`MOST_PIECES`]. `comments` begin with the newest. They change nothing
/// about the pieces of the text.
pub fn cut_page<'a>(
    title: &'a str,
    body: impl IntoIterator<Item = Block<'a>>,
    comments: impl IntoIterator<Item = &'a str>,
) -> CutPage {
    let text = cut(title, body).take(MOST_PIECES);
    let text: Vec<_> = text.map(|piece| keep(&piece)).collect();
    let comments = comments.into_iter();
    let comments = comments.flat_map(|said| cut_comment(title, said).collect::<Vec<_>>());
    let comments = comments.take(MOST_PIECES - text.len());
    CutPage {
        comments: comments.map(|piece| keep(&piece)).collect(),
        text,
    }
}

/// What is known of a page: of its text, and by itself of what people say about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PagePassages {
    pub text: Passages<OfText>,
    pub comments: Passages<OfComments>,
}

impl PagePassages {
    /// How many there are in all.
    #[must_use]
    pub fn count(&self) -> usize {
        self.text.0.len() + self.comments.0.len()
    }
}

#[cfg(test)]
mod tests {
    use zettel_text::BlockKind;

    use super::*;

    fn block(kind: BlockKind, text: &str) -> Block<'_> {
        Block { kind, text }
    }

    #[test]
    fn a_page_has_so_many_pieces_and_comments_take_what_is_left() {
        let heading = block(BlockKind::Heading, "A heading");
        for (headings, comments, texts, said) in [
            (0, 0, 1, 0),
            (3, 2, 3, 2),
            (60, 9, 60, 4),
            (1_000_000, 9, MOST_PIECES, 0),
        ] {
            let body = std::iter::repeat_n(heading, headings);
            let page = cut_page("Title", body, std::iter::repeat_n("Something", comments));
            let counts = (page.text.len(), page.comments.len());
            assert_eq!(counts, (texts, said), "{headings} {comments}");
        }
        let nothing = cut_page("", [], ["\n"]);
        assert!(nothing.text.is_empty() && nothing.comments.is_empty());
    }

    /// Whoever reads the text from a database need not read more.
    #[test]
    fn the_first_characters_have_every_piece_that_counts() {
        let long = "A heading that is long ".repeat(20);
        for line in ["x", "a word or two", &"long ".repeat(500), "日本語の文。"] {
            for heading in ["", "x", long.as_str()] {
                let pair = [(BlockKind::Heading, heading), (BlockKind::Text, line)];
                // Below one heading, and each below its own.
                for headings in [1, 300_000] {
                    let lines = pair.into_iter().cycle().take(300_000).enumerate();
                    let lines = lines.filter(|(at, (kind, text))| {
                        !text.is_empty() && (*kind == BlockKind::Text || *at < headings)
                    });
                    let lines: Vec<_> = lines.map(|(_, (kind, text))| block(kind, text)).collect();
                    let mut left = MOST_CHARACTERS;
                    let first = lines.iter().map_while(|line| {
                        left = left.checked_sub(line.text.chars().count() + 1)?;
                        Some(*line)
                    });
                    let first = cut_page("T", first, []);
                    assert_eq!(first, cut_page("T", lines.iter().copied(), []));
                }
            }
        }
    }
}
