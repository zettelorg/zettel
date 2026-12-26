//! The index as one person may see it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tantivy::query::FuzzyTermQuery;
use tantivy::{DocId, Term};
use zettel_find::constants::WORDS_OF_A_BEGINNING;
use zettel_find::{
    Errors, Form, Likeness, Pattern, PhraseWord, Similar, Speller, Vocabulary, WordEnd,
};
use zettel_text::is_word_token;

use crate::broken::{Broken, reading};
use crate::effort::Effort;
use crate::forms::{Inside, Shares, Stored, Times, both, count, stored};
use crate::people::People;
use crate::schema::Fields;
use crate::segment::{Part, Segment};

/// The index as one person may see it at one moment.
///
/// **Security rule: this is the only way to ask an index anything about words.** Every number, word and
/// page from it depends on pages that this person can read and on no others, or a person could find out,
/// one guess at a time, what is written on a page they cannot open.
///
/// Make one for each search. What it reads it remembers.
pub struct ReadableView {
    pub(crate) segments: Vec<Segment>,
    pub(crate) fields: Fields,
    pub(crate) people: People,
    pages: u32,
    effort: Arc<Effort>,
    memory: Mutex<Memory>,
    /// Why a count is wrong. A [`Vocabulary`] cannot say so itself.
    trouble: Mutex<Option<Broken>>,
}

struct Memory {
    times: HashMap<Asked, Arc<Times>>,
    /// By the number of the segment.
    in_titles: HashMap<(usize, Pattern, Likeness), Arc<Shares>>,
    /// The first words with a beginning. A query has few unfinished words, so there is always room.
    beginnings: HashMap<String, Arc<[String]>>,
    size: usize,
    most: usize,
}

impl Memory {
    /// Whether there is room for so many pages. It is taken then.
    fn has_room(&mut self, pages: usize) -> bool {
        // One more for the words themselves.
        let size = self.size + pages + 1;
        let has_room = size <= self.most;
        if has_room {
            self.size = size;
        }
        has_room
    }
}

/// What a view was asked, and about which segment.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Asked(usize, Part, What);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum What {
    Token(String, WordEnd),
    Form(Form),
    /// Where these words are in sequence.
    Places(Vec<PhraseWord>),
}

impl ReadableView {
    pub(crate) fn new(
        segments: Vec<Segment>,
        (fields, people): (Fields, People),
        most_answers: usize,
        effort: Arc<Effort>,
    ) -> Self {
        let pages = segments
            .iter()
            .map(|segment| segment.readable.count())
            .sum();
        Self {
            segments,
            fields,
            people,
            pages,
            effort,
            memory: Mutex::new(Memory {
                times: HashMap::new(),
                in_titles: HashMap::new(),
                beginnings: HashMap::new(),
                size: 0,
                most: most_answers,
            }),
            trouble: Mutex::default(),
        }
    }

    /// The pages of a segment that have `form`.
    pub(crate) fn times(
        &self,
        segment: &Segment,
        part: Part,
        form: &Form,
        inside: Inside,
    ) -> tantivy::Result<Arc<Times>> {
        match stored(form, inside) {
            Stored::Any(tokens) => {
                let mut all = Arc::new(Times::new());
                for (token, end) in tokens {
                    let more = self.token_times(segment, part, &token, end)?;
                    if all.is_empty() {
                        all = more;
                    } else if !more.is_empty() {
                        all = Arc::new(both(&all, &more));
                    }
                }
                Ok(all)
            }
            Stored::Phrase(words) => {
                let what = What::Form(form.clone());
                let count_all = || Ok(count(&self.sequences(segment, part, words)?));
                self.remembered(segment, part, what, count_all)
            }
            Stored::All(words) => {
                let what = What::Form(form.clone());
                self.remembered(segment, part, what, || {
                    let docs = segment.with_all(part, words)?;
                    Ok(docs.iter().map(|doc| (doc, 1)).collect())
                })
            }
        }
    }

    /// Where these words stand in sequence: each page with the place of the first word, in order.
    pub(crate) fn sequences(
        &self,
        segment: &Segment,
        part: Part,
        words: &[PhraseWord],
    ) -> tantivy::Result<Arc<Vec<(DocId, u32)>>> {
        let what = What::Places(words.to_vec());
        self.remembered(segment, part, what, || segment.sequences(part, words))
    }

    /// The pages of a segment that have one token, or for [`WordEnd::Open`] one that begins with it.
    pub(crate) fn token_times(
        &self,
        segment: &Segment,
        part: Part,
        token: &str,
        end: WordEnd,
    ) -> tantivy::Result<Arc<Times>> {
        let what = What::Token(token.to_owned(), end);
        self.remembered(segment, part, what, || segment.times(part, token, end))
    }

    fn remembered(
        &self,
        segment: &Segment,
        part: Part,
        what: What,
        read: impl FnOnce() -> tantivy::Result<Times>,
    ) -> tantivy::Result<Arc<Times>> {
        let asked = Asked(segment.number, part, what);
        if let Some(times) = self.memory().times.get(&asked) {
            return Ok(Arc::clone(times));
        }
        let times = Arc::new(read()?);
        let mut memory = self.memory();
        if memory.has_room(times.len()) {
            memory.times.insert(asked, Arc::clone(&times));
        }
        Ok(times)
    }

    /// The pages of a segment with a word in a title that answers a typed one, with how well it does.
    pub(crate) fn in_titles(
        &self,
        segment: &Segment,
        typed: &Pattern,
        likeness: Likeness,
    ) -> tantivy::Result<Arc<Shares>> {
        let asked = (segment.number, typed.clone(), likeness);
        if let Some(shares) = self.memory().in_titles.get(&asked) {
            return Ok(Arc::clone(shares));
        }
        let shares = Arc::new(segment.in_titles(typed, likeness)?);
        let mut memory = self.memory();
        if memory.has_room(shares.len()) {
            memory.in_titles.insert(asked, Arc::clone(&shares));
        }
        Ok(shares)
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first words with this beginning, over all segments together: which ones they are must not depend
    /// on how the pages are spread over the files.
    pub(crate) fn beginning_with(&self, start: &str) -> tantivy::Result<Arc<[String]>> {
        if let Some(words) = self.memory().beginnings.get(start) {
            return Ok(Arc::clone(words));
        }
        let mut words = BTreeSet::new();
        for segment in &self.segments {
            segment.beginning_with(start, WORDS_OF_A_BEGINNING, &mut words)?;
        }
        let words: Arc<[String]> = words.into_iter().collect();
        let mut memory = self.memory();
        memory
            .beginnings
            .insert(start.to_owned(), Arc::clone(&words));
        Ok(words)
    }

    /// How much work was done so far: entries of readable pages, and places of words on them. It is the same
    /// whatever else is in the index.
    #[must_use]
    pub fn effort(&self) -> u64 {
        self.effort.spent()
    }

    #[cfg(test)]
    pub(crate) fn answers_remembered(&self) -> usize {
        self.memory().size
    }

    /// Fails if anything that was asked so far had no true answer.
    pub(crate) fn check(&self) -> Result<(), Broken> {
        let mut trouble = self.trouble.lock().unwrap_or_else(PoisonError::into_inner);
        trouble.take().map_or(Ok(()), Err)
    }

    /// The answer, or nothing after a failure, which [`Self::check`] then tells.
    fn or_trouble<T: Default>(&self, read: impl FnOnce() -> tantivy::Result<T>) -> T {
        reading(read).unwrap_or_else(|broken| {
            let mut trouble = self.trouble.lock().unwrap_or_else(PoisonError::into_inner);
            trouble.get_or_insert(broken);
            T::default()
        })
    }

    fn count_all(&self, form: &Form) -> u32 {
        self.or_trouble(|| {
            let mut pages = 0;
            for segment in &self.segments {
                let times = self.times(segment, Part::Text, form, Inside::Not)?;
                pages += u32::try_from(times.len()).unwrap_or(u32::MAX);
            }
            Ok(pages)
        })
    }

    fn like(
        &self,
        word: &str,
        most: Errors,
        end: WordEnd,
    ) -> tantivy::Result<BTreeMap<String, u32>> {
        let term = Term::from_field_text(self.fields.text, word);
        let query = match end {
            WordEnd::Whole => FuzzyTermQuery::new(term, most.count(), true),
            WordEnd::Open => FuzzyTermQuery::new_prefix(term, most.count(), true),
        };
        let automaton = query.automaton()?;
        let mut found = BTreeMap::new();
        for segment in &self.segments {
            segment.each_like(&automaton, |token, pages| {
                if is_word_token(token) {
                    *found.entry(token.to_owned()).or_default() += pages;
                }
            })?;
        }
        Ok(found)
    }
}

impl Vocabulary for ReadableView {
    fn pages(&self) -> u32 {
        self.pages
    }

    fn count(&self, word: &str, end: WordEnd) -> u32 {
        self.count_all(&Form::Word(Pattern {
            text: word.to_owned(),
            end,
        }))
    }

    fn count_forms(&self, stem: &str) -> u32 {
        self.count_all(&Form::Stem(stem.to_owned()))
    }

    fn similar(&self, word: &str, most: Errors, end: WordEnd) -> Vec<Similar> {
        let like = self.or_trouble(|| self.like(word, most, end));
        // The automaton only finds what may be meant. What an error is, one place decides.
        let mut speller = Speller::new(word, most, end);
        let similar = like.into_iter().filter_map(|(word, pages)| {
            let errors = speller.errors(&word)?;
            Some(Similar {
                word,
                errors,
                pages,
            })
        });
        similar.collect()
    }
}

impl fmt::Debug for ReadableView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pages = &self.pages;
        f.debug_struct("ReadableView")
            .field("pages", pages)
            .finish_non_exhaustive()
    }
}
