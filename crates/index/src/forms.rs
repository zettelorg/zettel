//! Which readable pages of a segment have something, and how often.

use std::cmp::Ordering;

use tantivy::DocId;
use zettel_find::{Form, Likeness, Pattern, PhraseWord, Proof, Share, WordEnd, quality};
use zettel_text::{form_tokens, initials_token, is_word_token, kin_tokens, part_token};

use crate::docs::Docs;
use crate::segment::{Part, Segment};

/// The pages that have something, in order, each with the number of times.
pub(crate) type Times = Vec<(DocId, u32)>;

/// The pages that have an answer in a title, in order, each with the best one.
pub(crate) type Proofs = Vec<(DocId, Proof)>;

/// Pages in order, each with how much of something it has.
pub(crate) type Shares = Vec<(DocId, Share)>;

/// Whether the words inside `camelCase` names count. They do for plain words of a query. Quotes and
/// exclusions mean what was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Inside {
    Counts,
    Not,
}

/// What a form is in the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stored<'f> {
    /// Any of these tokens, wherever they are.
    Any(Vec<(String, WordEnd)>),
    /// These words at fixed distances.
    Phrase(&'f [PhraseWord]),
    /// All of these words, in any place.
    All(&'f [Pattern]),
}

pub(crate) fn stored(form: &Form, inside: Inside) -> Stored<'_> {
    match form {
        Form::Word(word) => {
            let mut tokens = vec![(word.text.clone(), word.end)];
            match inside {
                Inside::Counts => tokens.push((part_token(&word.text), word.end)),
                Inside::Not => {}
            }
            Stored::Any(tokens)
        }
        Form::Stem(form) => Stored::Any(whole(form_tokens(form))),
        Form::Akin(word) => Stored::Any(whole(kin_tokens(word))),
        Form::Initials(text) => Stored::Any(whole([initials_token(text)])),
        Form::Phrase(words) => Stored::Phrase(words),
        Form::All(words) => Stored::All(words),
    }
}

fn whole(tokens: impl IntoIterator<Item = String>) -> Vec<(String, WordEnd)> {
    let tokens = tokens.into_iter();
    tokens.map(|token| (token, WordEnd::Whole)).collect()
}

impl Segment {
    /// The pages that have `token`, or for [`WordEnd::Open`] one that begins with it.
    pub(crate) fn times(&self, part: Part, token: &str, end: WordEnd) -> tantivy::Result<Times> {
        match end {
            WordEnd::Whole => {
                let mut times = Times::new();
                self.each(part, token, end, |doc, count| times.push((doc, count)))?;
                Ok(times)
            }
            WordEnd::Open => {
                let mut tally = Tally::new(self);
                self.each(part, token, end, |doc, count| {
                    tally.change(doc, |sum: &mut u32| *sum = sum.saturating_add(count));
                })?;
                Ok(tally.all())
            }
        }
    }

    /// The pages that have any of these words.
    pub(crate) fn times_of_any(&self, part: Part, words: &[String]) -> tantivy::Result<Times> {
        let mut tally = Tally::new(self);
        for word in words {
            self.each(part, word, WordEnd::Whole, |doc, count| {
                tally.change(doc, |sum: &mut u32| *sum = sum.saturating_add(count));
            })?;
        }
        Ok(tally.all())
    }

    /// The pages with a word in a title that answers a typed one, with the best answer of each.
    pub(crate) fn in_titles(&self, typed: &Pattern, likeness: Likeness) -> tantivy::Result<Proofs> {
        let mut tally: Tally<Option<Proof>> = Tally::new(self);
        let answer = |token: &str| {
            is_word_token(token)
                .then(|| quality(&typed.text, token, typed.end, likeness))
                .flatten()
        };
        self.each_title_word(&typed.text, answer, |doc, proof: Proof| {
            tally.change(doc, |best| {
                if best.is_none_or(|best| proof.share() > best.share()) {
                    *best = Some(proof);
                }
            });
        })?;
        let all = tally.all().into_iter();
        Ok(all.filter_map(|(doc, best)| Some((doc, best?))).collect())
    }

    /// The pages that have all of these words, in any place.
    pub(crate) fn with_all<'w>(
        &self,
        part: Part,
        words: impl IntoIterator<Item = &'w Pattern>,
    ) -> tantivy::Result<Docs> {
        let mut all: Option<Docs> = None;
        for word in words {
            let mut docs = self.no_docs();
            self.each(part, &word.text, word.end, |doc, _| docs.insert(doc))?;
            match &mut all {
                Some(all) => all.keep(&docs),
                None => all = Some(docs),
            }
        }
        Ok(all.unwrap_or_else(|| self.no_docs()))
    }

    /// Where these words stand in sequence: each page with the place of the first word, in order.
    pub(crate) fn sequences(
        &self,
        part: Part,
        words: &[PhraseWord],
    ) -> tantivy::Result<Vec<(DocId, u32)>> {
        let is_whole = |word: &&PhraseWord| word.pattern.end == WordEnd::Whole;
        let (whole, open): (Vec<_>, Vec<_>) = words.iter().partition(is_whole);
        let mut starts = self.whole_sequences(part, &whole)?;
        for word in open {
            // Very many words can be meant, so most of them are left out by a look at their pages.
            let docs = match &starts {
                Some(starts) => &self.docs_of(starts),
                None => &self.readable,
            };
            let offset = offset(word);
            let mut found = Vec::new();
            self.each_places(part, &word.pattern.text, WordEnd::Open, docs, |places| {
                places.each(docs, |doc, places| {
                    let at = places.iter().filter_map(|place| place.checked_sub(offset));
                    // Without a whole word there is nothing to compare it with yet.
                    let is_start = |at: &(DocId, u32)| {
                        starts
                            .as_ref()
                            .is_none_or(|starts| starts.binary_search(at).is_ok())
                    };
                    found.extend(at.map(|start| (doc, start)).filter(is_start));
                })
            })?;
            found.sort_unstable();
            found.dedup();
            starts = Some(found);
        }
        Ok(starts.unwrap_or_default())
    }

    /// The pages of a list, as a set.
    pub(crate) fn docs_of<T>(&self, list: &[(DocId, T)]) -> Docs {
        let mut docs = self.no_docs();
        list.iter().for_each(|(doc, _)| docs.insert(*doc));
        docs
    }

    /// The same for the words that have to be as they are. `None` if there are none.
    fn whole_sequences(
        &self,
        part: Part,
        words: &[&PhraseWord],
    ) -> tantivy::Result<Option<Vec<(DocId, u32)>>> {
        let docs = &self.with_all(part, words.iter().map(|word| &word.pattern))?;
        let mut found = Vec::new();
        for word in words {
            self.each_places(part, &word.pattern.text, WordEnd::Whole, docs, |places| {
                found.push((offset(word), places));
                Ok(())
            })?;
        }
        if found.len() < words.len() {
            return Ok(Some(Vec::new()));
        }
        let Some(((first, places), rest)) = found.split_first_mut() else {
            return Ok(None);
        };
        let mut starts = Vec::new();
        let mut here: Vec<u32> = Vec::new();
        for doc in docs.iter() {
            here.clear();
            here.extend(
                places
                    .on(doc)?
                    .iter()
                    .filter_map(|place| place.checked_sub(*first)),
            );
            for (offset, places) in &mut *rest {
                if here.is_empty() {
                    break;
                }
                let next = places.on(doc)?;
                here.retain(|start| next.binary_search(&start.saturating_add(*offset)).is_ok());
            }
            starts.extend(here.iter().map(|start| (doc, *start)));
        }
        Ok(Some(starts))
    }
}

/// How many words after the first one it comes.
fn offset(word: &PhraseWord) -> u32 {
    u32::try_from(word.offset).unwrap_or(u32::MAX)
}

/// How often each page is in a list of places.
pub(crate) fn count(places: &[(DocId, u32)]) -> Times {
    let of_page = places.chunk_by(|a, b| a.0 == b.0).filter_map(|places| {
        let (doc, _) = places.first()?;
        Some((*doc, u32::try_from(places.len()).unwrap_or(u32::MAX)))
    });
    of_page.collect()
}

/// The pages of both, with their times added up.
pub(crate) fn both(mut a: &[(DocId, u32)], mut b: &[(DocId, u32)]) -> Times {
    let mut all = Vec::with_capacity(a.len().max(b.len()));
    while let ([first, rest_a @ ..], [second, rest_b @ ..]) = (a, b) {
        match first.0.cmp(&second.0) {
            Ordering::Less => {
                all.push(*first);
                a = rest_a;
            }
            Ordering::Greater => {
                all.push(*second);
                b = rest_b;
            }
            Ordering::Equal => {
                all.push((first.0, first.1.saturating_add(second.1)));
                (a, b) = (rest_a, rest_b);
            }
        }
    }
    all.extend_from_slice(a);
    all.extend_from_slice(b);
    all
}

/// Something for each page that has one of several words.
struct Tally<T> {
    of: Vec<T>,
    docs: Docs,
}

impl<T: Copy + Default> Tally<T> {
    fn new(segment: &Segment) -> Self {
        let docs = segment.no_docs();
        Self {
            of: vec![T::default(); docs.room()],
            docs,
        }
    }

    fn change(&mut self, doc: DocId, change: impl FnOnce(&mut T)) {
        self.docs.insert(doc);
        if let Some(of) = usize::try_from(doc).ok().and_then(|at| self.of.get_mut(at)) {
            change(of);
        }
    }

    fn all(self) -> Vec<(DocId, T)> {
        let of = |doc| self.of.get(usize::try_from(doc).ok()?).copied();
        self.docs
            .iter()
            .filter_map(|doc| Some((doc, of(doc)?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn the_pages_of_both_are_in_order(
            a in prop::collection::btree_map(0..40_u32, 1..9_u32, 0..20),
            b in prop::collection::btree_map(0..40_u32, 1..9_u32, 0..20),
        ) {
            let mut sum: BTreeMap<u32, u32> = a.clone();
            for (doc, times) in &b {
                *sum.entry(*doc).or_default() += times;
            }
            let [a, b] = [a, b].map(|list| list.into_iter().collect::<Vec<_>>());
            prop_assert_eq!(both(&a, &b), sum.into_iter().collect::<Vec<_>>());
        }
    }
}
