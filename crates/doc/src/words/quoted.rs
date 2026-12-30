//! The words that a comment is to be about, by what they say.

use std::ops::Range;

use super::excerpt::BLOCK_END;
use super::search::{NotOne, Searched};
use super::shown::{as_markdown, shown};
use crate::blocks::{clean, inline};
use crate::engine::{MarkHolders, Node, NodePath, TextPlace, Tree};
use crate::markdown::Names;
use crate::schema::engine_config;

/// Why a quote is not the words of a comment.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuoteError {
    #[error("the quote {0}")]
    NotOne(#[from] NotOne),
    /// A comment lies on text. A mention and a link to a page have none of their own.
    #[error(
        "the quote is only a mention or a link to a page, and a comment is about text: quote some of the words beside it"
    )]
    NoText,
}

/// The stretch of a document whose text says `quote`: from the first letter of it that is text to the last one.
/// [`DocEngine::range_between`](crate::engine::DocEngine::range_between) ties it to those letters.
///
/// A quote is the text as it is read, or its Markdown. It is in one block, or in one cell of a table, and can go
/// over marks, line breaks, mentions and links to pages. `names` are those that whoever quotes can see. Code is not
/// looked at, as it takes no comment. How much text a comment may be about is for whoever puts the mark there to say.
///
/// # Errors
///
/// When the words are not in exactly one place.
pub fn quoted(tree: &Tree, names: &Names, quote: &str) -> Result<Range<TextPlace>, QuoteError> {
    let quote = clean(quote.trim());
    let mut page = PageText::default();
    let holders = engine_config().mark_holders;
    page.add(&tree.children, &mut Vec::new(), &holders, names);

    let mut readings = vec![quote.clone().into_owned()];
    let markdown = as_markdown(&quote, names).map(|reading| reading.text);
    readings.extend(markdown.filter(|text| **text != *quote));
    let place = Searched::new(&page.text).one(&readings)?;
    page.letters_in(&place).ok_or(QuoteError::NoText)
}

/// All lines of a page that take a comment, one after the other as they are read, with a [`BLOCK_END`] behind each.
/// No quote has that, so none is found over two of them.
#[derive(Debug, Default)]
struct PageText {
    text: String,
    letters: Vec<Letters>,
}

/// The part of it that a text of the document has.
#[derive(Debug)]
struct Letters {
    place: Range<usize>,
    node: NodePath,
}

impl PageText {
    /// Recursion is safe: no document in an engine nests deeper than its limit.
    fn add(&mut self, nodes: &[Node], path: &mut Vec<usize>, holders: &MarkHolders, names: &Names) {
        for (index, node) in nodes.iter().enumerate() {
            let Node::Element(element) = node else {
                continue;
            };
            path.push(index);
            match holders.contains(&element.name) {
                true => self.add_line(&element.children, path, names),
                false => self.add(&element.children, path, holders, names),
            }
            path.pop();
        }
    }

    fn add_line(&mut self, nodes: &[Node], path: &[usize], names: &Names) {
        for (index, node) in nodes.iter().enumerate() {
            match node {
                Node::Text(runs) => {
                    let start = self.text.len();
                    self.text.extend(runs.iter().map(|run| run.text.as_str()));
                    self.letters.push(Letters {
                        place: start..self.text.len(),
                        node: NodePath([path, &[index]].concat()),
                    });
                }
                Node::Element(element) => match inline(element) {
                    Some(inline) => self.text.push_str(&shown(&inline, names)),
                    // Something that nobody can read, or that a newer version knows.
                    None => self.text.push(BLOCK_END),
                },
                Node::Foreign => self.text.push(BLOCK_END),
            }
        }
        self.text.push(BLOCK_END);
    }

    /// From the first letter of the document in a stretch of this text to the last one.
    fn letters_in(&self, stretch: &Range<usize>) -> Option<Range<TextPlace>> {
        // A text without a letter is no place to begin or to end.
        let is_in_it = |it: &&Letters| {
            !it.place.is_empty() && it.place.start < stretch.end && it.place.end > stretch.start
        };
        let mut inside = self.letters.iter().filter(is_in_it);
        let first = inside.next()?;
        let last = inside.next_back().unwrap_or(first);
        let place = |letters: &Letters, at: usize| {
            let before = self.text.get(letters.place.start..at).unwrap_or_default();
            TextPlace {
                text: letters.node.clone(),
                offset: before.encode_utf16().count(),
            }
        };
        let start = place(first, stretch.start.max(first.place.start));
        let end = place(last, stretch.end.min(last.place.end));
        Some(start..end)
    }
}
