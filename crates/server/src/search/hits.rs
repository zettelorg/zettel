//! What a result looks like in the answer.

use zettel_api::{
    Edge, Emphasis, ReadAs, SearchCertainty, SearchCoverage, SearchHit, SearchRank, SearchReason,
    SearchSnippet, TextPart,
};
use zettel_db::search::FoundPage;
use zettel_db::{Scope, Way};
use zettel_doc::blocks::SearchText;
use zettel_text::{Block, Segment, Snippet, TitleWord, title_words};

use super::look::{How, Row};
use super::marks::Marks;
use crate::app_error::AppError;
use crate::pages::PageAddresses;
use crate::{AppState, Lane};

/// Of how many results the whole text is read if what was found in it stands far down. The others go without a
/// piece of it.
const FAR_DOWN: usize = 3;
/// How much text is looked at in one go then, in bytes: a little less than a snippet is made from.
const PART: usize = 60_000;

/// A result with what the database says about the page.
#[derive(Debug)]
pub(super) struct Page {
    pub(super) row: Row,
    pub(super) found: FoundPage,
}

impl Page {
    /// Where the text of the page has what was looked for, as far as the text was read.
    pub(super) fn snippet(&self) -> Option<Snippet> {
        let lines: Vec<Block<'_>> = self.found.text.lines().collect();
        self.row.marks.snippet(&lines)
    }

    fn is_cut(&self) -> bool {
        self.found
            .text
            .to_stored()
            .chars()
            .nth(FoundPage::TEXT_CHARS - 1)
            .is_some()
    }

    pub(super) fn into_hit(
        self,
        snippet: Option<Snippet>,
        typed: &str,
        addresses: &PageAddresses,
    ) -> SearchHit {
        let Self { row, found } = self;
        let FoundPage {
            node,
            way: Way { path, workspace },
            text: _,
        } = found;
        // It may have been renamed since it was found.
        let name = row
            .name
            .filter(|name| node.other_names.iter().any(|it| it.as_str() == name));
        SearchHit {
            title: parts(row.marks.title(node.title.as_str())),
            name: name.map(|name| parts(row.marks.title(&name))),
            path,
            snippet: snippet.map(|snippet| SearchSnippet {
                parts: parts(snippet.segments),
                start: edge(snippet.start),
                end: edge(snippet.end),
            }),
            reason: match row.how {
                How::AsTyped => SearchReason::AsTyped,
                How::ReadOtherwise => SearchReason::Respelled,
                How::WithoutSome => SearchReason::Without {
                    words: row
                        .detail
                        .missing
                        .iter()
                        .map(|word| as_typed(typed, word))
                        .collect(),
                },
            },
            certainty: match row.rank {
                SearchRank::Best { certainty, .. } => certainty,
                SearchRank::Date { .. } => SearchCertainty::Complete,
            },
            coverage: if row.detail.is_in_part {
                SearchCoverage::InPart
            } else {
                SearchCoverage::Whole
            },
            url: addresses.of(&workspace, node.id),
            page: node,
        }
    }
}

/// Looks through the whole text of the first few pages in which something was found further down than was read.
pub(super) async fn look_further(
    state: &AppState,
    scope: &Scope,
    (pages, snippets): &mut (Vec<Page>, Vec<Option<Snippet>>),
) -> Result<(), AppError> {
    let without = pages
        .iter()
        .zip(snippets)
        .filter(|(page, snippet)| snippet.is_none() && page.row.detail.is_in_text && page.is_cut());
    for (page, snippet) in without.take(FAR_DOWN) {
        let Some(text) = state.db().text_of_page(scope, page.row.page).await? else {
            continue;
        };
        let marks = std::sync::Arc::clone(&page.row.marks);
        let cpu = &state.search().shared.cpu;
        *snippet = cpu
            .run(Lane::Search, move || first_found(&text, &marks))
            .await?;
    }
    Ok(())
}

/// The first part of a long text that has something to mark.
fn first_found(text: &SearchText, marks: &Marks) -> Option<Snippet> {
    let lines: Vec<Block<'_>> = text.lines().collect();
    let mut rest = lines.as_slice();
    let mut is_first = true;
    while !rest.is_empty() {
        let mut bytes = 0;
        let end = rest.iter().position(|line| {
            bytes += line.text.len() + 1;
            bytes > PART
        });
        let (part, after) = rest.split_at(end.unwrap_or(rest.len()).max(1));
        if let Some(mut snippet) = marks.snippet(part) {
            let elided = zettel_text::Edge::Elided;
            if !is_first {
                snippet.start = elided;
            }
            if !after.is_empty() {
                snippet.end = elided;
            }
            return Some(snippet);
        }
        (rest, is_first) = (after, false);
    }
    None
}

/// How words were read, if not as they were typed. Each stands on a page that is sent.
pub(super) fn read_as(pages: &[Page], typed: &str) -> Vec<ReadAs> {
    let mut read: Vec<ReadAs> = Vec::new();
    for spelled in pages.iter().flat_map(|page| &page.row.detail.spelled) {
        let was = as_typed(typed, &spelled.typed);
        let at = read.iter().position(|it| it.typed == was);
        match at.and_then(|at| read.get_mut(at)) {
            Some(known) if known.words.contains(&spelled.word) => {}
            Some(known) => known.words.push(spelled.word.clone()),
            None => read.push(ReadAs {
                typed: was,
                words: vec![spelled.word.clone()],
            }),
        }
    }
    read
}

/// A word as somebody typed it. The analyzer gives it in lower case and without accents.
fn as_typed(text: &str, folded: &str) -> String {
    let is_it = |piece: &&str| {
        let words = title_words(piece).words;
        words.iter().map(TitleWord::text).eq([folded])
    };
    let piece = text.split_whitespace().find(is_it);
    let piece = piece.map(|piece| piece.trim_matches(|c: char| !c.is_alphanumeric()));
    piece.unwrap_or(folded).to_owned()
}

fn parts(segments: Vec<Segment>) -> Vec<TextPart> {
    let part = |segment: Segment| TextPart {
        text: segment.text,
        emphasis: match segment.emphasis {
            zettel_text::Emphasis::Plain => Emphasis::Plain,
            zettel_text::Emphasis::Highlighted => Emphasis::Matched,
        },
    };
    segments.into_iter().map(part).collect()
}

fn edge(edge: zettel_text::Edge) -> Edge {
    match edge {
        zettel_text::Edge::Complete => Edge::Whole,
        zettel_text::Edge::Elided => Edge::Cut,
    }
}

#[cfg(test)]
#[path = "hits_tests.rs"]
mod tests;
