//! The words of all titles in one segment, kept in memory: each typed word is compared with every one of
//! them, and reading them from the index takes ten times as long.

use std::sync::Arc;

use tantivy::index::SegmentId;
use tantivy::{InvertedIndexReader, SegmentReader};
use zettel_text::is_word_token;

use crate::schema::Fields;

/// Whether a readable page has a word is not known here, so only [`crate::segment`] looks at them.
#[derive(Debug, Default)]
pub(crate) struct TitleWords {
    /// The words one after the other.
    text: String,
    /// Where each ends.
    ends: Vec<usize>,
}

impl TitleWords {
    pub(crate) fn read(index: &InvertedIndexReader) -> tantivy::Result<Self> {
        let mut words = Self::default();
        let mut terms = index.terms().stream()?;
        while terms.advance() {
            if let Ok(word) = std::str::from_utf8(terms.key())
                && is_word_token(word)
            {
                words.text.push_str(word);
                words.ends.push(words.text.len());
            }
        }
        words.text.shrink_to_fit();
        words.ends.shrink_to_fit();
        Ok(words)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> {
        let mut start = 0;
        self.ends.iter().filter_map(move |end| {
            let word = self.text.get(start..*end);
            start = *end;
            word
        })
    }
}

/// Those of the segments that were used last.
#[derive(Debug, Default)]
pub(crate) struct AllTitleWords(Vec<(SegmentId, Arc<TitleWords>)>);

impl AllTitleWords {
    /// Those of all `segments`, in order. What belongs to segments that are gone is forgotten.
    pub(crate) fn now(
        &mut self,
        segments: &[SegmentReader],
        fields: &Fields,
    ) -> tantivy::Result<Vec<Arc<TitleWords>>> {
        let words = segments.iter().map(|segment| {
            let id = segment.segment_id();
            if let Some((_, words)) = self.0.iter().find(|(other, _)| *other == id) {
                return Ok((id, Arc::clone(words)));
            }
            let index = segment.inverted_index(fields.title)?;
            Ok((id, Arc::new(TitleWords::read(&index)?)))
        });
        let words: Vec<_> = words.collect::<tantivy::Result<_>>()?;
        self.0 = words;
        Ok(self.0.iter().map(|(_, words)| Arc::clone(words)).collect())
    }
}
