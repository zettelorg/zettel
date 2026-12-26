//! The words of all titles in one segment, kept in memory: a typed word can be inside any of them, and
//! reading them from the index takes ten times as long.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use tantivy::index::SegmentId;
use tantivy::{InvertedIndexReader, SegmentReader};
use zettel_find::constants::SHORTEST_PART;

use crate::listed::{ListCode, split};
use crate::schema::Fields;

/// Whether a page that is still there has a word is not known here, so only [`crate::segment`] looks at them.
#[derive(Debug, Default)]
pub(crate) struct TitleWords {
    /// The words one after the other, each with a [`GAP`] behind it: list by list, and in each in the order of
    /// their letters.
    text: String,
    /// Where each begins and where the last gap ends.
    starts: Vec<usize>,
    /// Which words each list has, in the order of the lists.
    lists: Vec<(ListCode, Range<usize>)>,
}

/// No word has a control character.
const GAP: char = '\n';

impl TitleWords {
    pub(crate) fn read(index: &InvertedIndexReader) -> tantivy::Result<Self> {
        let mut words = Self {
            starts: vec![0],
            ..Self::default()
        };
        let mut tokens = index.terms().stream()?;
        while tokens.advance() {
            if let Some((list, word)) = split(tokens.key()) {
                words.add(list, word);
            }
        }
        words.text.shrink_to_fit();
        words.starts.shrink_to_fit();
        words.lists.shrink_to_fit();
        Ok(words)
    }

    /// Adds the next word of a list.
    fn add(&mut self, list: ListCode, word: &str) {
        let at = self.starts.len() - 1;
        self.push(word);
        match self.lists.last_mut() {
            Some((last, words)) if *last == list => words.end = at + 1,
            Some(_) | None => self.lists.push((list, at..at + 1)),
        }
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

    /// The words of each of these lists.
    fn of<'l>(&'l self, lists: &'l [ListCode]) -> impl Iterator<Item = Range<usize>> + 'l {
        let place = |list| {
            self.lists
                .binary_search_by_key(list, |(list, _)| *list)
                .ok()
        };
        let of = move |list| Some(self.lists.get(place(list)?)?.1.clone());
        lists.iter().filter_map(of)
    }

    /// All words in some lists that can answer a typed one, each once, and few others:
    /// [`zettel_find::quality`] needs the first letters of a word to be the same, or the typed one to be
    /// inside it.
    pub(crate) fn like(&self, lists: &[ListCode], typed: &str) -> BTreeSet<&str> {
        let first = typed.char_indices().nth(SHORTEST_PART);
        let beginning = first.map_or(typed, |(end, _)| typed.get(..end).unwrap_or(typed));
        let all = self.of(lists).flat_map(|words| {
            let same = self.places_beginning_with(&words, beginning);
            same.chain(self.containing(&words, typed))
        });
        all.filter_map(|at| self.word(at)).collect()
    }

    /// All words in some lists that begin with `start`, each once.
    pub(crate) fn beginning_with(&self, lists: &[ListCode], start: &str) -> BTreeSet<&str> {
        let all = self
            .of(lists)
            .flat_map(|words| self.places_beginning_with(&words, start));
        all.filter_map(|at| self.word(at)).collect()
    }

    fn places_beginning_with(&self, words: &Range<usize>, start: &str) -> Range<usize> {
        let is_before = |at: &usize| self.word(*at).is_some_and(|word| word < start);
        let from = partition_point(words.clone(), is_before);
        let is_same = |at: &usize| self.word(*at).is_some_and(|word| word.starts_with(start));
        from..partition_point(from..words.end, is_same)
    }

    /// Where `part` is in one of `words`, some more than once.
    fn containing<'w>(
        &'w self,
        words: &Range<usize>,
        part: &'w str,
    ) -> impl Iterator<Item = usize> + use<'w> {
        let place = |at: usize| self.starts.get(at).copied().unwrap_or_default();
        let from = place(words.start);
        let text = self.text.get(from..place(words.end)).unwrap_or_default();
        // Everything contains nothing.
        let part = Some(part).filter(|part| !part.is_empty());
        let found = part
            .into_iter()
            .flat_map(move |part| text.match_indices(part));
        found.map(move |(place, _)| self.starts.partition_point(|start| *start <= from + place) - 1)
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
            let index = segment.inverted_index(fields.title_vocabulary)?;
            Ok((id, Arc::new(TitleWords::read(&index)?)))
        });
        let words: Vec<_> = words.collect::<tantivy::Result<_>>()?;
        self.0 = words;
        Ok(self.0.iter().map(|(_, words)| Arc::clone(words)).collect())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use uuid::Uuid;
    use zettel_api::AccessListId;
    use zettel_find::{Likeness, WordEnd, quality};

    use super::*;

    proptest! {
        #[test]
        fn no_word_that_answers_is_left_out(
            words in prop::collection::btree_set((0_u128..5, "[ab東]{1,7}|[0-1]{1,4}"), 0..60),
            lists in prop::collection::btree_set(0_u128..6, 0..5),
            typed in "[ab東]{1,6}|[0-1]{1,3}",
        ) {
            let code = |list: &u128| ListCode::new(AccessListId(Uuid::from_u128(*list)));
            let mut all = TitleWords { starts: vec![0], ..TitleWords::default() };
            let in_order: BTreeSet<_> = words.iter().map(|(list, word)| (code(list), word)).collect();
            in_order.iter().for_each(|(list, word)| all.add(*list, word));
            let codes: Vec<ListCode> = lists.iter().map(code).collect::<BTreeSet<_>>().into_iter().collect();
            let mine = || words.iter().filter(|(list, _)| lists.contains(list)).map(|(_, word)| word.as_str());

            let answers = |word: &&str| {
                let of = |end| quality(&typed, word, end, Likeness::Guessed);
                of(WordEnd::Open).or(of(WordEnd::Whole)).is_some()
            };
            let like = all.like(&codes, &typed);
            prop_assert!(like.is_subset(&mine().collect()), "a word of another list");
            let like: BTreeSet<&str> = like.into_iter().filter(answers).collect();
            prop_assert_eq!(like, mine().filter(answers).collect());
            let begin = mine().filter(|word| word.starts_with(&typed)).collect();
            prop_assert_eq!(all.beginning_with(&codes, &typed), begin);
        }
    }
}
