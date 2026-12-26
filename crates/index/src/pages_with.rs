//! Which pages have a word, readable or not.

use std::fmt;

use tantivy::postings::{BlockSegmentPostings, TermInfo};
use tantivy::schema::IndexRecordOption;
use tantivy::{DocId, InvertedIndexReader};

/// Reads the pages of one word after the other. A beginning can have ten thousands of words, most of them
/// on one page, so the room for reading is used again.
pub(crate) struct PagesWith<'i> {
    index: &'i InvertedIndexReader,
    postings: Option<BlockSegmentPostings>,
}

impl<'i> PagesWith<'i> {
    pub(crate) fn new(index: &'i InvertedIndexReader) -> Self {
        Self {
            index,
            postings: None,
        }
    }

    fn open(&mut self, word: &TermInfo) -> tantivy::Result<&mut BlockSegmentPostings> {
        let postings = match self.postings.take() {
            Some(mut postings) => {
                self.index
                    .reset_block_postings_from_terminfo(word, &mut postings)?;
                postings
            }
            None => self
                .index
                .read_block_postings_from_terminfo(word, IndexRecordOption::WithFreqs)?,
        };
        Ok(self.postings.insert(postings))
    }

    /// Passes on every page that has the word, and how often.
    pub(crate) fn each(
        &mut self,
        word: &TermInfo,
        mut visit: impl FnMut(DocId, u32),
    ) -> tantivy::Result<()> {
        let postings = self.open(word)?;
        while !postings.docs().is_empty() {
            for (doc, times) in postings.docs().iter().zip(postings.freqs()) {
                visit(*doc, *times);
            }
            postings.advance();
        }
        Ok(())
    }

    /// Whether the word is on a page that is wanted.
    pub(crate) fn has_any(
        &mut self,
        word: &TermInfo,
        is_wanted: impl Fn(DocId) -> bool,
    ) -> tantivy::Result<bool> {
        let postings = self.open(word)?;
        while !postings.docs().is_empty() {
            if postings.docs().iter().any(|doc| is_wanted(*doc)) {
                return Ok(true);
            }
            postings.advance();
        }
        Ok(false)
    }
}

impl fmt::Debug for PagesWith<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PagesWith").finish_non_exhaustive()
    }
}
