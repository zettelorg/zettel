//! One segment of an index as somebody may see it.
//!
//! **Security rule: nothing leaves this module in which a page has a part that this person cannot read.**
//! Every page is looked up among the readable ones before anybody else hears of it, and a word is only
//! named if a readable page has it.
//!
//! Tantivy's own queries and scores are not used. They count all pages, and even with other counts they add
//! up a score in an order that depends on how many pages have each word, so that hidden pages change its
//! last digits.

use std::fmt;
use std::sync::Arc;

use tantivy::postings::{BlockSegmentPostings, TermInfo};
use tantivy::query::DfaWrapper;
use tantivy::schema::{Field, IndexRecordOption};
use tantivy::{DocId, InvertedIndexReader, SegmentReader, Term};
use uuid::Uuid;
use zettel_text::WordEnd;

use crate::columns::Columns;
use crate::docs::Docs;
use crate::pages_with::PagesWith;
use crate::places::Places;
use crate::schema::{Fields, id_term};
use crate::starts::is_stored;
use crate::title_words::TitleWords;

pub(crate) struct Segment {
    /// Its place among the segments of a view.
    pub(crate) number: usize,
    pub(crate) columns: Columns,
    /// The pages that this person can read.
    pub(crate) readable: Arc<Docs>,
    reader: SegmentReader,
    title: Words,
    title_words: Arc<TitleWords>,
    text: Words,
    /// Beginnings of words, as if they were words.
    starts: Words,
}

/// Where words are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// In the title or another name.
    Title,
    /// Anywhere, titles included.
    Text,
}

/// Whether to go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    Go,
    Stop,
}

struct Words {
    field: Field,
    index: Arc<InvertedIndexReader>,
}

impl Segment {
    pub(crate) fn open(
        number: usize,
        reader: &SegmentReader,
        fields: &Fields,
        readable: Arc<Docs>,
        title_words: Arc<TitleWords>,
    ) -> tantivy::Result<Self> {
        let words = |field| {
            let index = reader.inverted_index(field)?;
            tantivy::Result::Ok(Words { field, index })
        };
        Ok(Self {
            number,
            columns: Columns::open(reader)?,
            readable,
            title: words(fields.title)?,
            title_words,
            text: words(fields.text)?,
            starts: words(fields.starts)?,
            reader: reader.clone(),
        })
    }

    /// An empty set of pages.
    pub(crate) fn no_docs(&self) -> Docs {
        Docs::none(self.reader.max_doc())
    }

    fn words(&self, part: Part) -> &Words {
        match part {
            Part::Title => &self.title,
            Part::Text => &self.text,
        }
    }

    /// The readable pages with one of these ids in a field of ids.
    pub(crate) fn with_any(&self, field: Field, ids: &[Uuid]) -> tantivy::Result<Docs> {
        let mut docs = self.no_docs();
        for id in ids {
            self.add_term(&id_term(field, *id), &mut docs)?;
        }
        Ok(docs)
    }

    /// Adds the readable pages that have `term`.
    pub(crate) fn add_term(&self, term: &Term, docs: &mut Docs) -> tantivy::Result<()> {
        let index = self.reader.inverted_index(term.field())?;
        if let Some(postings) = index.read_block_postings(term, IndexRecordOption::Basic)? {
            each_doc(postings, |doc| {
                self.if_readable(doc, |doc| docs.insert(doc));
            });
        }
        Ok(())
    }

    fn if_readable(&self, doc: DocId, then: impl FnOnce(DocId)) {
        if self.readable.has(doc) {
            then(doc);
        }
    }

    /// Passes on each readable page that has `token`, or for [`WordEnd::Open`] one that begins with it, and
    /// how often. A page can come several times, for different tokens.
    pub(crate) fn each(
        &self,
        part: Part,
        token: &str,
        end: WordEnd,
        mut visit: impl FnMut(DocId, u32),
    ) -> tantivy::Result<()> {
        let (words, end) = match (part, end) {
            // What begins with it is one token there.
            (Part::Text, WordEnd::Open) if is_stored(token) => (&self.starts, WordEnd::Whole),
            (Part::Text | Part::Title, _) => (self.words(part), end),
        };
        let mut pages = PagesWith::new(&words.index);
        words.each(token, end, |_, info| {
            pages.each(info, |doc, times| {
                self.if_readable(doc, |doc| visit(doc, times))
            })?;
            Ok(Next::Go)
        })
    }

    /// Asks `wanted` about each word of the titles that is anything like `typed`. For those it says
    /// something of, passes that on with each readable page that has the word.
    pub(crate) fn each_title_word<T: Copy>(
        &self,
        typed: &str,
        mut wanted: impl FnMut(&str) -> Option<T>,
        mut visit: impl FnMut(DocId, T),
    ) -> tantivy::Result<()> {
        for word in self.title_words.like(typed) {
            if let Some(found) = wanted(word) {
                self.each(Part::Title, word, WordEnd::Whole, |doc, _| {
                    visit(doc, found)
                })?;
            }
        }
        Ok(())
    }

    /// Adds the first `most` tokens that begin with `start` and that a readable page has.
    pub(crate) fn beginning_with(
        &self,
        start: &str,
        most: usize,
        found: &mut Vec<String>,
    ) -> tantivy::Result<()> {
        let mut left = most;
        let mut pages = PagesWith::new(&self.text.index);
        self.text.each(start, WordEnd::Open, |token, info| {
            if left == 0 {
                return Ok(Next::Stop);
            }
            if pages.has_any(info, |doc| self.readable.has(doc))? {
                found.push(token.to_owned());
                left -= 1;
            }
            Ok(Next::Go)
        })
    }

    /// Passes on the tokens that `automaton` accepts and that a readable page has, with the number of those
    /// pages.
    pub(crate) fn each_like(
        &self,
        automaton: &DfaWrapper,
        mut visit: impl FnMut(&str, u32),
    ) -> tantivy::Result<()> {
        let mut tokens = self.text.index.terms().search(automaton).into_stream()?;
        let mut pages = PagesWith::new(&self.text.index);
        while let Some((token, info)) = tokens.next() {
            let mut count = 0;
            pages.each(info, |doc, _| self.if_readable(doc, |_| count += 1))?;
            if count > 0
                && let Ok(token) = std::str::from_utf8(token)
            {
                visit(token, count);
            }
        }
        Ok(())
    }

    /// Passes on where each token stands that is `token`, or for [`WordEnd::Open`] begins with it, if one of
    /// the pages in `docs` has it.
    pub(crate) fn each_places<'s>(
        &'s self,
        part: Part,
        token: &str,
        end: WordEnd,
        docs: &Docs,
        mut visit: impl FnMut(Places<'s>),
    ) -> tantivy::Result<()> {
        let words = self.words(part);
        let mut pages = PagesWith::new(&words.index);
        words.each(token, end, |_, info| {
            if !pages.has_any(info, |doc| docs.has(doc))? {
                return Ok(Next::Go);
            }
            let option = IndexRecordOption::WithFreqsAndPositions;
            let postings = words.index.read_postings_from_terminfo(info, option)?;
            visit(Places::new(&self.readable, postings));
            Ok(Next::Go)
        })
    }
}

impl Words {
    /// Passes on each token that is `token`, or for [`WordEnd::Open`] begins with it, in order. Nobody has
    /// checked yet whether a readable page has it, so it must not get out of this module.
    fn each(
        &self,
        token: &str,
        end: WordEnd,
        mut visit: impl FnMut(&str, &TermInfo) -> tantivy::Result<Next>,
    ) -> tantivy::Result<()> {
        if end == WordEnd::Whole {
            let info = self
                .index
                .get_term_info(&Term::from_field_text(self.field, token))?;
            return match info {
                Some(info) => visit(token, &info).map(drop),
                None => Ok(()),
            };
        }
        let mut tokens = self.index.terms().range().ge(token).into_stream()?;
        while let Some((found, info)) = tokens.next() {
            if !found.starts_with(token.as_bytes()) {
                break;
            }
            let Ok(found) = std::str::from_utf8(found) else {
                continue;
            };
            if visit(found, info)? == Next::Stop {
                break;
            }
        }
        Ok(())
    }
}

/// Passes on every page of a list.
pub(crate) fn each_doc(mut postings: BlockSegmentPostings, mut visit: impl FnMut(DocId)) {
    while !postings.docs().is_empty() {
        postings.docs().iter().for_each(|doc| visit(*doc));
        postings.advance();
    }
}

impl fmt::Debug for Segment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Segment").finish_non_exhaustive()
    }
}
