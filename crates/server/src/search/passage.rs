//! What is shown of a page that says something similar: the piece of it that is nearest, as the page is now.

use zettel_api::{
    Emphasis, FoundBy, FoundIn, SearchCertainty, SearchCoverage, SearchHit, SearchReason,
    SearchSnippet, TextPart,
};
use zettel_db::Way;
use zettel_db::search::FoundPage;
use zettel_index::NearPiece;
use zettel_meaning::{Kind, Piece, PieceHash, cut, cut_comment};
use zettel_text::{Block, BlockKind, SnippetWidth, beginning};

use super::hits::{edge, parts};

/// A page that is shown, with what the database says about it now.
pub(super) struct Similar {
    pub(super) found: FoundPage,
    /// What people say about it, if that is what is near.
    pub(super) said: Vec<String>,
    pub(super) piece: NearPiece,
    /// How many words the index has counted in all of its text, of which `found` has the beginning.
    pub(super) words: u32,
}

/// Where a piece is on its page, and how it begins.
struct Shown {
    found_in: FoundIn,
    snippet: Option<SearchSnippet>,
}

pub(super) fn hit(similar: Similar) -> SearchHit {
    let Similar {
        found,
        said,
        piece,
        words: indexed,
    } = similar;
    let title = found.node.title.as_str();
    let (shown, usual) = match piece {
        NearPiece::Text(hash) => {
            // Not only those that a model reads: what comes after the last of them says that the text goes on.
            let pieces = cut(title, found.text.lines());
            (of_piece(pieces, hash), FoundIn::Text)
        }
        NearPiece::Comment(hash) => {
            let pieces = said.iter().flat_map(|said| cut_comment(title, said));
            let shown = of_piece(pieces, hash).map(|shown| Shown {
                found_in: FoundIn::Comment,
                ..shown
            });
            (shown, FoundIn::Comment)
        }
    };
    // It was changed since the model has read it. The page is still about that, most likely, and there is nothing to show.
    let shown = shown.unwrap_or(Shown {
        found_in: usual,
        snippet: None,
    });
    let words = found.text.to_stored().split_whitespace().count();
    let title = TextPart {
        text: title.to_owned(),
        emphasis: Emphasis::Plain,
    };
    let FoundPage {
        node,
        way: Way { path, url },
        text: _,
    } = found;
    let by = FoundBy {
        title_parts: Some(title)
            .into_iter()
            .filter(|it| !it.text.is_empty())
            .collect(),
        found_as: None,
        path,
        snippet: shown.snippet,
        reason: SearchReason::ByMeaning,
        certainty: SearchCertainty::Guessed,
        coverage: SearchCoverage::Whole,
        found_in: vec![shown.found_in],
        words: u32::try_from(words).unwrap_or(u32::MAX).max(indexed),
        url,
    };
    SearchHit::new(node, by)
}

/// The piece that says this, among those of the page as it is now.
fn of_piece<'a, K: Kind>(
    pieces: impl Iterator<Item = Piece<'a, K>>,
    hash: PieceHash<K>,
) -> Option<Shown> {
    let mut pieces = pieces.enumerate().peekable();
    while let Some((at, piece)) = pieces.next() {
        if piece.hash() == hash {
            let edges = (at == 0, pieces.peek().is_none());
            return Some(shown(&piece, edges));
        }
    }
    None
}

fn shown<K: Kind>(piece: &Piece<'_, K>, (is_first, is_last): (bool, bool)) -> Shown {
    if piece.lines().is_empty() {
        let found_in = if piece.heading().is_empty() {
            FoundIn::Title
        } else {
            FoundIn::Heading
        };
        let snippet = None;
        return Shown { found_in, snippet };
    }
    let lines = piece.lines().iter().map(|text| Block {
        kind: BlockKind::Text,
        text,
    });
    let begins = beginning(&lines.collect::<Vec<_>>(), SnippetWidth::default());
    let goes_on = |is_there| {
        if is_there {
            zettel_text::Edge::Complete
        } else {
            zettel_text::Edge::Elided
        }
    };
    Shown {
        found_in: FoundIn::Text,
        snippet: Some(SearchSnippet {
            parts: parts(begins.segments),
            start: edge(goes_on(is_first)),
            end: edge(begins.end.max(goes_on(is_last))),
            heading: Some(piece.heading().to_owned()).filter(|it| !it.is_empty()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: BlockKind, text: &str) -> Block<'_> {
        Block { kind, text }
    }

    #[test]
    fn the_piece_that_is_near_is_found_again() {
        let long = "Boil the peas for an hour. ".repeat(20);
        let page = [
            block(BlockKind::Text, "Before"),
            block(BlockKind::Heading, "Soup"),
            block(BlockKind::Text, &long),
            block(BlockKind::Heading, "Bread"),
        ];
        let pieces: Vec<_> = cut("Food", page).collect();
        let find = |at: usize| of_piece(cut("Food", page), pieces[at].hash()).unwrap();
        let soup = find(1);
        let snippet = soup.snippet.unwrap();
        assert_eq!(soup.found_in, FoundIn::Text);
        assert_eq!(snippet.heading.as_deref(), Some("Soup"));
        assert_eq!(
            (snippet.start, snippet.end),
            (zettel_api::Edge::Cut, zettel_api::Edge::Cut)
        );
        let [part] = snippet.parts.as_slice() else {
            panic!("{:?}", snippet.parts);
        };
        assert!(part.text.starts_with("Boil") && part.text.chars().count() <= 200);
        assert_eq!(part.emphasis, Emphasis::Plain);
        assert_eq!(find(2).found_in, FoundIn::Heading);
        assert_eq!(find(0).snippet.unwrap().start, zettel_api::Edge::Whole);
        // The page is called something else by now.
        assert!(of_piece(cut("Meals", page), pieces[1].hash()).is_none());
        let title = cut("Food", []).next().unwrap().hash();
        let title = of_piece(cut("Food", []), title).unwrap();
        assert_eq!((title.found_in, title.snippet), (FoundIn::Title, None));
    }
}
