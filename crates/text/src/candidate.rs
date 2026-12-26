//! Searching pages whose index entry is incomplete.

use std::ops::ControlFlow;

use super::excerpt::{cut_end, offsets};
use super::literal::text_type;
use super::matcher::{Match, Matcher};
use super::query::SearchQuery;
use super::snippet::{Snippet, SnippetWidth, snippet_around};
use super::tsvector::Block;

text_type! {
    /// The text form of a `tsquery` that also finds pages that do not match. Bind it as `text` and
    /// cast it: `$1::text::tsquery`.
    ///
    /// Rows found with it are [`Candidate`]s. This is a type of its own so that it cannot be passed
    /// where a [`TsQueryLiteral`](super::TsQueryLiteral) and its exact results are expected.
    CandidateTsQuery
}

/// A row found with a [`CandidateTsQuery`], which may be wrong. Only
/// [`CandidateSearch::confirm`] turns it into a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate<T>(T);

impl<T> Candidate<T> {
    /// Wrap each row where the query is run.
    pub fn new(row: T) -> Self {
        Self(row)
    }

    /// The row, to load the text of its page. It is not a result yet: do not show it.
    pub fn unconfirmed(&self) -> &T {
        &self.0
    }
}

/// A row whose page matches.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Confirmed<T> {
    pub row: T,
    /// Taken from the place where the page matches.
    pub snippet: Snippet,
}

/// What reading the page of a candidate showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation<T> {
    Confirmed(Confirmed<T>),
    /// The page does not match.
    Rejected,
    /// The limit of this search was reached first. The page may or may not match.
    Unchecked(Candidate<T>),
}

/// Whether a search looked at everything it should.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Completeness {
    Complete,
    /// Some candidates were left unchecked, so results may be missing. Tell the user.
    LimitReached,
}

/// The search of pages whose [`Coverage`](super::Coverage) is not `Full`. It lasts for one request
/// and limits how much text that request reads.
#[derive(Debug)]
pub struct CandidateSearch<'q> {
    query: &'q SearchQuery,
    /// Looks for the required phrases, then the excluded ones.
    matcher: Matcher<'q>,
    bytes_left: usize,
    completeness: Completeness,
}

/// How a query finds the pages whose [`Coverage`](super::Coverage) is not `Full`.
#[derive(Debug)]
#[must_use = "pages with limited coverage are searched too, in one of two ways"]
pub enum LimitedPages<'q> {
    /// Search them with [`SearchQuery::to_tsquery`], like all other pages. Every page it finds is
    /// right. Pages can still be missing if their coverage is
    /// [`Coverage::WordsMissing`](super::Coverage::WordsMissing), which nothing can change.
    Strict,
    /// Search them with this, and show only what it confirms.
    Check(Box<CandidateSearch<'q>>),
}

impl SearchQuery {
    /// How to search the pages whose [`Coverage`](super::Coverage) is not `Full`. Their index
    /// entries cannot answer for sequences of words, nor for exclusions.
    pub fn limited_pages(&self) -> LimitedPages<'_> {
        let has_sequence = self.required.iter().any(|phrase| phrase.is_sequence());
        if !has_sequence && self.excluded.is_empty() {
            return LimitedPages::Strict;
        }
        LimitedPages::Check(Box::new(CandidateSearch {
            query: self,
            matcher: Matcher::new(self.required.iter().chain(&self.excluded)),
            bytes_left: CandidateSearch::MAX_BYTES,
            completeness: Completeness::Complete,
        }))
    }
}

impl CandidateSearch<'_> {
    /// How much text one search reads to check candidates, in bytes. This takes about 60 ms.
    /// Building the snippet of a confirmed page reads up to 64 KB more.
    pub const MAX_BYTES: usize = 2 * 1024 * 1024;

    /// The query that finds the candidates.
    #[must_use]
    pub fn tsquery(&self) -> CandidateTsQuery {
        CandidateTsQuery(self.query.render_relaxed())
    }

    /// Reads the page of `candidate` to see whether it matches.
    ///
    /// Check candidates in the order they would be shown and stop when there are enough. Once the
    /// limit is reached, every further one comes back unchecked.
    pub fn confirm<T>(
        &mut self,
        candidate: Candidate<T>,
        title: &str,
        body: &[Block<'_>],
        width: SnippetWidth,
    ) -> Confirmation<T> {
        match self.read(title, body) {
            Verdict::MatchesAt(place) => Confirmation::Confirmed(Confirmed {
                row: candidate.0,
                snippet: snippet_around(place, body, self.query, width),
            }),
            Verdict::Fails => Confirmation::Rejected,
            Verdict::Undecided => {
                self.completeness = Completeness::LimitReached;
                Confirmation::Unchecked(candidate)
            }
        }
    }

    /// Whether any candidate was left unchecked so far.
    #[must_use]
    pub fn completeness(&self) -> Completeness {
        self.completeness
    }

    fn read(&mut self, title: &str, body: &[Block<'_>]) -> Verdict {
        if self.bytes_left == 0 {
            return Verdict::Undecided;
        }
        let mut allowance = Allowance {
            bytes: self.bytes_left,
            is_exceeded: false,
        };
        let title = allowance.take(title);
        let blocks: Vec<(usize, &str)> = offsets(body)
            .map(|(offset, text)| (offset, allowance.take(text)))
            .collect();

        let mut check = Check::new(self.query);
        self.matcher
            .scan([(0, title)], |_, matches| check.visit(0, matches));
        if !check.is_decided() {
            self.matcher
                .scan(blocks, |at, matches| check.visit(at, matches));
        }
        self.bytes_left = if check.is_decided() {
            // Reading stopped there.
            let used = title.len() + check.place;
            self.bytes_left.saturating_sub(used)
        } else {
            allowance.bytes
        };
        check.verdict(&allowance)
    }
}

/// The text that may still be read.
struct Allowance {
    bytes: usize,
    is_exceeded: bool,
}

impl Allowance {
    /// The part of `text` there is room for.
    fn take<'t>(&mut self, text: &'t str) -> &'t str {
        let read = &text[..cut_end(text, self.bytes)];
        if read.len() < text.len() {
            self.is_exceeded = true;
            self.bytes = 0;
        }
        // Each block costs something, even if it is empty.
        self.bytes = self.bytes.saturating_sub(read.len() + 1);
        read
    }
}

enum Verdict {
    /// The page matches, and this is the offset in the body where the last of the required
    /// phrases is first found.
    MatchesAt(usize),
    Fails,
    Undecided,
}

/// What was found in a page so far.
struct Check {
    /// For each required phrase, whether it was found.
    is_found: Vec<bool>,
    has_exclusions: bool,
    is_excluded: bool,
    /// Where the latest news was.
    place: usize,
}

impl Check {
    fn new(query: &SearchQuery) -> Self {
        Self {
            is_found: vec![false; query.required.len()],
            has_exclusions: !query.excluded.is_empty(),
            is_excluded: false,
            place: 0,
        }
    }

    fn visit(&mut self, at: usize, matches: &[Match]) -> ControlFlow<()> {
        for found in matches {
            match self.is_found.get_mut(found.phrase) {
                Some(is_found) if *is_found => {}
                Some(is_found) => {
                    *is_found = true;
                    self.place = at;
                }
                None => {
                    self.is_excluded = true;
                    self.place = at;
                }
            }
        }
        if self.is_decided() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    fn has_everything(&self) -> bool {
        self.is_found.iter().all(|is_found| *is_found)
    }

    /// Whether the rest of the page cannot change the verdict.
    fn is_decided(&self) -> bool {
        self.is_excluded || (self.has_everything() && !self.has_exclusions)
    }

    fn verdict(&self, allowance: &Allowance) -> Verdict {
        if self.is_excluded {
            Verdict::Fails
        } else if allowance.is_exceeded && !self.is_decided() {
            Verdict::Undecided
        } else if self.has_everything() {
            Verdict::MatchesAt(self.place)
        } else {
            Verdict::Fails
        }
    }
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;
