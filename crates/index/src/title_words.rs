//! The words of all titles in one segment, kept in memory: a typed word can be inside any of them, and
//! reading them from the index takes ten times as long.

use std::ops::Range;
use std::sync::Arc;

use tantivy::index::SegmentId;
use tantivy::{InvertedIndexReader, SegmentReader};
use zettel_find::constants::SAME_LETTERS;
use zettel_text::is_word_token;

use crate::schema::Fields;

/// Whether a readable page has a word is not known here, so only [`crate::segment`] looks at them.
#[derive(Debug, Default)]
pub(crate) struct TitleWords {
    /// The words one after the other in the order of their letters, each with a [`GAP`] behind it.
    text: String,
    /// Where each begins and where the last gap ends.
    starts: Vec<usize>,
}

/// No word has a control character.
const GAP: char = '\n';

impl TitleWords {
    pub(crate) fn read(index: &InvertedIndexReader) -> tantivy::Result<Self> {
        let mut words = Self {
            text: String::new(),
            starts: vec![0],
        };
        let mut terms = index.terms().stream()?;
        while terms.advance() {
            if let Ok(word) = std::str::from_utf8(terms.key())
                && is_word_token(word)
            {
                words.push(word);
            }
        }
        words.text.shrink_to_fit();
        words.starts.shrink_to_fit();
        Ok(words)
    }

    fn push(&mut self, word: &str) {
        self.text.push_str(word);
        self.text.push(GAP);
        self.starts.push(self.text.len());
    }

    fn word(&self, at: usize) -> Option<&str> {
        let range = *self.starts.get(at)?..*self.starts.get(at + 1)?;
        self.text.get(range)?.strip_suffix(GAP)
    }

    /// All words that can answer a typed one, and few others: [`zettel_find::quality`] needs the first
    /// letters of a word to be the same, or the typed one to be inside it.
    pub(crate) fn like(&self, typed: &str) -> impl Iterator<Item = &str> {
        let first = typed.char_indices().nth(SAME_LETTERS);
        let beginning = first.map_or(typed, |(end, _)| typed.get(..end).unwrap_or(typed));
        let same = self.beginning_with(beginning);
        let inside = self.containing(typed).filter({
            let same = same.clone();
            move |at| !same.contains(at)
        });
        same.chain(inside).filter_map(|at| self.word(at))
    }

    fn beginning_with(&self, start: &str) -> Range<usize> {
        let words = 0..self.starts.len().saturating_sub(1);
        let is_before = |at: &usize| self.word(*at).is_some_and(|word| word < start);
        let from = partition_point(words.clone(), is_before);
        let is_same = |at: &usize| self.word(*at).is_some_and(|word| word.starts_with(start));
        from..partition_point(from..words.end, is_same)
    }

    /// Each word once that has `part` in it.
    fn containing(&self, part: &str) -> impl Iterator<Item = usize> {
        let mut last = None;
        // Everything contains nothing.
        let part = Some(part).filter(|part| !part.is_empty());
        let found = part
            .into_iter()
            .flat_map(|part| self.text.match_indices(part));
        found.filter_map(move |(place, _)| {
            let at = self.starts.partition_point(|start| *start <= place) - 1;
            (last != Some(at)).then(|| {
                last = Some(at);
                at
            })
        })
    }
}

/// The first number of a range for which `is_before` does not hold, if it holds for all before that.
fn partition_point(range: Range<usize>, is_before: impl Fn(&usize) -> bool) -> usize {
    let (mut from, mut to) = (range.start, range.end);
    while from < to {
        let middle = from.midpoint(to);
        if is_before(&middle) {
            from = middle + 1;
        } else {
            to = middle;
        }
    }
    from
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;
    use zettel_find::{Likeness, WordEnd, quality};

    use super::*;

    proptest! {
        #[test]
        fn no_word_that_answers_is_left_out(
            words in prop::collection::btree_set("[ab東]{1,7}|[0-1]{1,4}", 0..40),
            typed in "[ab東]{1,6}|[0-1]{1,3}",
        ) {
            let mut all = TitleWords { text: String::new(), starts: vec![0] };
            words.iter().for_each(|word| all.push(word));
            let answers = |word: &str| {
                let of = |end| quality(&typed, word, end, Likeness::Guessed);
                of(WordEnd::Open).or(of(WordEnd::Whole)).is_some()
            };
            let like: Vec<&str> = all.like(&typed).collect();
            let expected: BTreeSet<&str> =
                words.iter().map(String::as_str).filter(|word| answers(word)).collect();
            let found: Vec<&str> = like.iter().copied().filter(|word| answers(word)).collect();
            prop_assert_eq!(found.len(), expected.len());
            prop_assert_eq!(BTreeSet::from_iter(found), expected);
        }
    }
}
