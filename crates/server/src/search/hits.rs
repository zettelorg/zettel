//! What a result looks like in the answer.

use zettel_api::{
    Edge, Emphasis, FoundBy, FoundIn, ReadAs, SearchCertainty, SearchCoverage, SearchHit,
    SearchRank, SearchReason, SearchSnippet, TextPart,
};
use zettel_db::search::FoundPage;
use zettel_db::{Scope, Way};
use zettel_doc::blocks::SearchText;
use zettel_find::{Whole, copies_last};
use zettel_text::{Block, BlockKind, Segment, Snippet, TitleWord, title_words};

use super::look::Row;
use super::marks::Marks;
use crate::app_error::AppError;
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
    /// What people say about it, if it was found by that.
    pub(super) said: Vec<String>,
}

/// The pieces of a page that have what was looked for.
#[derive(Debug, Default)]
pub(super) struct Cut {
    pub(super) text: Option<Snippet>,
    said: Option<Snippet>,
}

impl Page {
    /// Where the text of the page has what was looked for, as far as the text was read.
    pub(super) fn cut(&self) -> Cut {
        let lines: Vec<Block<'_>> = self.found.text.lines().collect();
        let said = self.said.iter().map(|text| Block {
            kind: BlockKind::Comment,
            text,
        });
        Cut {
            text: self.row.marks.snippet(&lines),
            said: self.row.marks.snippet(&said.collect::<Vec<_>>()),
        }
    }

    /// Where it was found.
    fn found_in(&self, cut: &Cut, title: &[TextPart]) -> Vec<FoundIn> {
        let elsewhere = self.row.detail.elsewhere;
        let is_marked = |part: &TextPart| part.emphasis == Emphasis::Matched;
        let places = [
            (title.iter().any(is_marked), FoundIn::Title),
            (self.row.name.is_some(), FoundIn::OtherName),
            (elsewhere.in_tag, FoundIn::Tag),
            (elsewhere.in_heading, FoundIn::Heading),
            (cut.text.is_some(), FoundIn::Text),
            (elsewhere.in_comment, FoundIn::Comment),
            (self.row.detail.is_above, FoundIn::PageAbove),
            (elsewhere.by_person, FoundIn::Author),
        ];
        let places = places.into_iter().filter(|(is_there, _)| *is_there);
        places.map(|(_, place)| place).collect()
    }

    fn is_cut(&self) -> bool {
        self.found
            .text
            .to_stored()
            .chars()
            .nth(FoundPage::TEXT_CHARS - 1)
            .is_some()
    }

    pub(super) fn into_hit(self, cut: Cut, typed: &str) -> SearchHit {
        let title_parts = parts(self.row.marks.title(self.found.node.title.as_str()));
        let found_in = self.found_in(&cut, &title_parts);
        // Of a list by date the index says nothing.
        let words = self.found.text.to_stored().split_whitespace().count();
        let words = u32::try_from(words).unwrap_or(u32::MAX);
        let snippet = cut.text.or(cut.said);
        let Self { row, found, .. } = self;
        let FoundPage {
            node,
            way: Way { path, url },
            text: _,
        } = found;
        // It may have been renamed since it was found.
        let name = row
            .name
            .filter(|name| node.other_names.iter().any(|it| it.as_str() == name));
        let found = FoundBy {
            title_parts,
            found_as: name.map(|name| parts(row.marks.title(&name))),
            path,
            snippet: snippet.map(|snippet| SearchSnippet {
                parts: parts(snippet.segments),
                start: edge(snippet.start),
                end: edge(snippet.end),
                heading: snippet.heading,
            }),
            reason: match row.whole {
                Whole::Title | Whole::AsTyped | Whole::Scattered => SearchReason::AsTyped,
                Whole::Respelled => SearchReason::Respelled,
                Whole::WordMissing => SearchReason::Without {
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
            found_in,
            words: row.detail.words.max(words),
            url,
        };
        SearchHit::new(node, found)
    }
}

/// The results with every copy behind the others.
pub(super) fn without_repetition(pages: Vec<(Page, Cut)>) -> Vec<(Page, Cut)> {
    copies_last(pages, |(page, _)| (page.row.whole, page.row.detail.content))
}

/// Looks through the whole text of the first few pages in which something was found further down than was read.
pub(super) async fn look_further(
    state: &AppState,
    scope: &Scope,
    (pages, cuts): &mut (Vec<Page>, Vec<Cut>),
) -> Result<(), AppError> {
    let without = pages
        .iter()
        .zip(cuts)
        .filter(|(page, cut)| cut.text.is_none() && page.row.detail.is_in_text && page.is_cut());
    for (page, cut) in without.take(FAR_DOWN) {
        let Some(text) = state.db().text_of_page(scope, page.row.page).await? else {
            continue;
        };
        let marks = std::sync::Arc::clone(&page.row.marks);
        let cpu = &state.search().shared.cpu;
        cut.text = cpu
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
    // The last one of the parts before.
    let mut heading: Option<&str> = None;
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
            snippet.heading = snippet.heading.or_else(|| heading.map(str::to_owned));
            return Some(snippet);
        }
        let mut headings = part.iter().filter(|line| line.kind == BlockKind::Heading);
        heading = headings.next_back().map(|line| line.text).or(heading);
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
pub(super) fn as_typed(text: &str, folded: &str) -> String {
    let is_it = |piece: &&str| {
        let words = title_words(piece).words;
        words.iter().map(TitleWord::text).eq([folded])
    };
    let piece = text.split_whitespace().find(is_it);
    let piece = piece.map(|piece| piece.trim_matches(|c: char| !c.is_alphanumeric()));
    piece.unwrap_or(folded).to_owned()
}

pub(super) fn parts(segments: Vec<Segment>) -> Vec<TextPart> {
    let part = |segment: Segment| TextPart {
        text: segment.text,
        emphasis: match segment.emphasis {
            zettel_text::Emphasis::Plain => Emphasis::Plain,
            zettel_text::Emphasis::Highlighted => Emphasis::Matched,
        },
    };
    segments.into_iter().map(part).collect()
}

pub(super) fn edge(edge: zettel_text::Edge) -> Edge {
    match edge {
        zettel_text::Edge::Complete => Edge::Whole,
        zettel_text::Edge::Elided => Edge::Cut,
    }
}

#[cfg(test)]
#[path = "hits_tests.rs"]
mod tests;
