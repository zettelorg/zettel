//! One segment of an index as somebody may see it.
//!
//! **Security rule: nothing leaves this module in which a page has a part that this person cannot read.**
//! Every page is looked up among the readable ones before anybody else hears of it, and a word is only
//! named if a readable page has it. For what it costs to look, see [`crate::listed`].
//!
//! Tantivy's own queries and scores are not used. They count all pages, and even with other counts they add
//! up a score in an order that depends on how many pages have each word, so that hidden pages change its
//! last digits.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use tantivy::postings::{BlockSegmentPostings, TermInfo};
use tantivy::schema::{Field, IndexRecordOption};
use tantivy::{DocId, InvertedIndexReader, SegmentReader, Term};
use tantivy_fst::Automaton;
use uuid::Uuid;
use zettel_text::WordEnd;

use crate::columns::Columns;
use crate::docs::Docs;
use crate::effort::Effort;
use crate::listed::{Among, Beginning, ListCode, split};
use crate::pages_with::PagesWith;
use crate::places::Places;
use crate::schema::{Fields, id_term};
use crate::starts::is_stored;
use crate::title_words::TitleWords;

pub(crate) struct Segment {
    /// Its place among the segments of a view.
    pub(crate) number: usize,
    /// Its place among all that the index has, those without a page for this person included.
    pub(crate) reader_number: usize,
    pub(crate) columns: Columns,
    /// The pages that this person can read.
    pub(crate) readable: Arc<Docs>,
    reader: SegmentReader,
    /// The lists that this person can read, in order.
    lists: Arc<[ListCode]>,
    effort: Arc<Effort>,
    title: Words,
    title_words: Arc<TitleWords>,
    text: Words,
    headings: Words,
    tagged: Words,
    comments: Words,
    /// Beginnings of words, as if they were words.
    starts: Words,
    /// Words by list. No other field is searched for a beginning or for something similar.
    vocabulary: Words,
    /// Long ones backwards, likewise.
    endings: Words,
}

/// From where words are looked through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// They are written as they are.
    FromStart,
    /// They are written from the last letter to the first, and only long ones.
    FromEnd,
}

/// Where words are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// In the title or another name.
    Title,
    /// Anywhere, titles included.
    Text,
    /// In a heading.
    Headings,
    /// In the name of a tag.
    Tags,
    /// In what people say about the page.
    Comments,
}

struct Words {
    field: Field,
    index: Arc<InvertedIndexReader>,
}

impl Segment {
    pub(crate) fn open(
        (number, reader_number): (usize, usize),
        reader: &SegmentReader,
        fields: &Fields,
        readable: Arc<Docs>,
        title_words: Arc<TitleWords>,
        (lists, effort): (Arc<[ListCode]>, Arc<Effort>),
    ) -> tantivy::Result<Self> {
        let words = |field| {
            let index = reader.inverted_index(field)?;
            tantivy::Result::Ok(Words { field, index })
        };
        Ok(Self {
            number,
            reader_number,
            columns: Columns::open(reader)?,
            readable,
            title: words(fields.title)?,
            title_words,
            text: words(fields.text)?,
            headings: words(fields.headings)?,
            tagged: words(fields.tagged)?,
            comments: words(fields.comments)?,
            starts: words(fields.starts)?,
            vocabulary: words(fields.vocabulary)?,
            endings: words(fields.endings)?,
            lists,
            effort,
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
            Part::Headings => &self.headings,
            Part::Tags => &self.tagged,
            Part::Comments => &self.comments,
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
                if self.readable.has(doc) {
                    docs.insert(doc);
                }
            });
        }
        Ok(())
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
        match (part, end) {
            (_, WordEnd::Whole) => self.each_with(self.words(part), token, &mut visit),
            // What begins with it is one token there.
            (Part::Text, WordEnd::Open) if is_stored(token) => {
                self.each_with(&self.starts, token, &mut visit)
            }
            (Part::Text, WordEnd::Open) => {
                self.each_word(Look::FromStart, Beginning(token), |_, info, pages| {
                    self.visit(info, pages, &mut visit)
                })
            }
            // These have few words, but no list of them. So whoever asks names the words, see `ReadableView::times`.
            (Part::Headings | Part::Tags | Part::Comments, WordEnd::Open) => Ok(()),
            (Part::Title, WordEnd::Open) => {
                let words = self.title_words.beginning_with(&self.lists, token);
                let mut words = words.into_iter();
                words.try_for_each(|word| self.each_with(&self.title, word, &mut visit))
            }
        }
    }

    /// Passes on each readable page that has one token.
    fn each_with(
        &self,
        words: &Words,
        token: &str,
        visit: &mut impl FnMut(DocId, u32),
    ) -> tantivy::Result<()> {
        let mut pages = PagesWith::new(&words.index);
        let info = words.info(token)?;
        info.map_or(Ok(()), |info| self.visit(&info, &mut pages, visit))
    }

    fn visit(
        &self,
        word: &TermInfo,
        pages: &mut PagesWith<'_>,
        visit: &mut impl FnMut(DocId, u32),
    ) -> tantivy::Result<()> {
        let mut count = 0;
        pages.each(word, |doc, times| {
            if self.readable.has(doc) {
                count += 1;
                visit(doc, times);
            }
        })?;
        self.effort.spend(count)
    }

    /// Passes on each word of the text that is in one of the person's lists and that `automaton` accepts,
    /// with a way to its pages. It comes once for each list, and may only be on pages that were deleted.
    fn each_word(
        &self,
        look: Look,
        automaton: impl Automaton<State: Clone>,
        mut visit: impl FnMut(&str, &TermInfo, &mut PagesWith<'_>) -> tantivy::Result<()>,
    ) -> tantivy::Result<()> {
        let among = Among {
            lists: &self.lists,
            word: automaton,
        };
        let words = match look {
            Look::FromStart => &self.vocabulary,
            Look::FromEnd => &self.endings,
        };
        let index = &words.index;
        let mut pages = PagesWith::new(index);
        let mut tokens = index.terms().search(among).into_stream()?;
        while let Some((token, info)) = tokens.next() {
            #[cfg(test)]
            crate::testing::looked_at_a_word();
            if let Some((_, word)) = split(token) {
                visit(word, info, &mut pages)?;
            }
        }
        Ok(())
    }

    /// Asks `wanted` about each word of the titles that is anything like `typed`. For those it says
    /// something of, passes that on with each readable page that has the word.
    pub(crate) fn each_title_word<T: Copy>(
        &self,
        typed: &str,
        mut wanted: impl FnMut(&str) -> Option<T>,
        mut visit: impl FnMut(DocId, T),
    ) -> tantivy::Result<()> {
        for word in self.title_words.like(&self.lists, typed) {
            if let Some(found) = wanted(word) {
                self.each_with(&self.title, word, &mut |doc, _| visit(doc, found))?;
            }
        }
        Ok(())
    }

    /// Adds the first `most` words that begin with `start` and that a readable page has. A beginning can have
    /// ten thousands of words, and no list is read further than that.
    pub(crate) fn beginning_with(
        &self,
        start: &str,
        most: usize,
        found: &mut BTreeSet<String>,
    ) -> tantivy::Result<()> {
        let index = &self.vocabulary.index;
        let mut pages = PagesWith::new(index);
        for list in self.lists.iter() {
            let first = format!("{}{start}", list.as_str());
            let mut tokens = index.terms().range().ge(&first).into_stream()?;
            let mut of_list = 0;
            while of_list < most
                && let Some((token, info)) = tokens.next()
                && token.starts_with(first.as_bytes())
                && let Some((_, word)) = split(token)
                && (found.len() < most || found.last().is_none_or(|last| word < last.as_str()))
            {
                #[cfg(test)]
                crate::testing::looked_at_a_word();
                let mut is_readable = false;
                pages.each(info, |doc, _| is_readable |= self.readable.has(doc))?;
                if is_readable {
                    of_list += 1;
                    found.insert(word.to_owned());
                }
                if found.len() > most {
                    found.pop_last();
                }
            }
        }
        Ok(())
    }

    /// Whether a word is on a readable page that is wanted. Those pages are what is counted as work: how many
    /// others are read depends on how the pages are spread over the files.
    fn is_on_any(
        &self,
        word: &TermInfo,
        pages: &mut PagesWith<'_>,
        is_wanted: impl Fn(DocId) -> bool,
    ) -> tantivy::Result<bool> {
        let mut count = 0;
        pages.each(word, |doc, _| {
            count += usize::from(self.readable.has(doc) && is_wanted(doc));
        })?;
        self.effort.spend(count)?;
        Ok(count > 0)
    }

    /// Passes on the words that `automaton` accepts and that a readable page has, with the number of those
    /// pages. A word can come several times.
    pub(crate) fn each_like(
        &self,
        look: Look,
        automaton: impl Automaton<State: Clone>,
        mut visit: impl FnMut(&str, u32),
    ) -> tantivy::Result<()> {
        self.each_word(look, automaton, |word, info, pages| {
            let mut count = 0;
            self.visit(info, pages, &mut |_, _| count += 1)?;
            if count > 0 {
                visit(word, count);
            }
            Ok(())
        })
    }

    /// Passes on where each token stands that is `token`, or for [`WordEnd::Open`] begins with it. Of those in
    /// texts only the ones that a page in `docs` has, because very many words can begin alike.
    pub(crate) fn each_places<'s>(
        &'s self,
        part: Part,
        token: &str,
        end: WordEnd,
        docs: &Docs,
        mut visit: impl FnMut(Places<'s>) -> tantivy::Result<()>,
    ) -> tantivy::Result<()> {
        let mut tokens = BTreeSet::new();
        match (part, end) {
            (_, WordEnd::Whole) => {
                tokens.insert(token.to_owned());
            }
            (Part::Title, WordEnd::Open) => {
                let words = self.title_words.beginning_with(&self.lists, token);
                tokens.extend(words.into_iter().map(str::to_owned));
            }
            // All that is in one of the others is in the text as well.
            (Part::Text | Part::Headings | Part::Tags | Part::Comments, WordEnd::Open) => self
                .each_word(Look::FromStart, Beginning(token), |word, info, pages| {
                    if self.is_on_any(info, pages, |doc| docs.has(doc))? {
                        tokens.insert(word.to_owned());
                    }
                    Ok(())
                })?,
        }
        let words = self.words(part);
        for token in tokens {
            if let Some(info) = words.info(&token)? {
                let option = IndexRecordOption::WithFreqsAndPositions;
                let postings = words.index.read_postings_from_terminfo(&info, option)?;
                visit(Places::new(&self.readable, &self.effort, postings))?;
            }
        }
        Ok(())
    }
}

impl Words {
    fn info(&self, token: &str) -> tantivy::Result<Option<TermInfo>> {
        Ok(self
            .index
            .get_term_info(&Term::from_field_text(self.field, token))?)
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
