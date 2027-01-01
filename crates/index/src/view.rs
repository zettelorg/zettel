//! The index as one person may see it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tantivy::query::FuzzyTermQuery;
use tantivy::{DocId, Term};
use tantivy_fst::Automaton;
use zettel_find::constants::WORDS_OF_A_BEGINNING;
use zettel_find::{
    Errors, FirstLetter, Form, Likeness, Pattern, PhraseWord, Similar, Speller, Vocabulary, WordEnd,
};
use zettel_text::is_word_token;

use crate::broken::{Broken, reading};
use crate::docs::Docs;
use crate::effort::Effort;
use crate::forms::{Inside, Proofs, Stored, Times, both, count, stored};
use crate::listed::{Beginning, BeginningLike};
use crate::lists::Comments;
use crate::people::People;
use crate::schema::{Fields, reversed};
use crate::segment::{Look, Part, Segment};
use crate::tree::Tree;

/// The index as one person may see it at one moment.
///
/// **Security rule: this is the only way to ask an index anything about words.** Every number, word and
/// page from it depends on pages that this person can read and on no others, or a person could find out,
/// one guess at a time, what is written on a page they cannot open.
///
/// Make one for each search. What it reads it remembers.
pub struct ReadableView {
    pub(crate) segments: Vec<Segment>,
    pub(crate) tree: Arc<Tree>,
    pub(crate) fields: Fields,
    pub(crate) people: People,
    /// Whether whoever sees this is told what people say. The pages are the right edition already: this is for what is
    /// not in the index.
    pub(crate) comments: Comments,
    pages: u32,
    effort: Arc<Effort>,
    memory: Mutex<Memory>,
    /// Why a count is wrong. A [`Vocabulary`] cannot say so itself.
    trouble: Mutex<Option<Broken>>,
}

struct Memory {
    times: HashMap<Asked, Arc<Times>>,
    in_titles: HashMap<Asked, Arc<Proofs>>,
    /// The first words with a beginning. A query has few unfinished words, so there is always room.
    beginnings: HashMap<String, Arc<[String]>>,
    /// The words that are like a typed one: few, and at most two answers for each word of a query.
    like: HashMap<(String, WordEnd, FirstLetter), Like>,
    /// What had no room. Which segments of an answer have some depends on how the pages are spread over the
    /// files, so reading it again is not counted as work.
    without_room: HashSet<Asked>,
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

/// Words that may be misspellings of another within so many errors, each with the number of its pages.
type Like = (Errors, Arc<BTreeMap<String, u32>>);

/// What a view was asked, and about which segment.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Asked(usize, Part, What);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum What {
    Token(String, WordEnd),
    Form(Form),
    /// Where these words are in sequence.
    Places(Vec<PhraseWord>),
    /// What answers this word.
    Answer(Pattern, Likeness),
}

impl ReadableView {
    pub(crate) fn new(
        (segments, tree): (Vec<Segment>, Arc<Tree>),
        (fields, people, comments): (Fields, People, Comments),
        most_answers: usize,
        effort: Arc<Effort>,
    ) -> Self {
        let pages = segments
            .iter()
            .map(|segment| segment.readable.count())
            .sum();
        Self {
            segments,
            tree,
            fields,
            people,
            comments,
            pages,
            effort,
            memory: Mutex::new(Memory {
                times: HashMap::new(),
                in_titles: HashMap::new(),
                beginnings: HashMap::new(),
                like: HashMap::new(),
                without_room: HashSet::new(),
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
                    let docs = match part {
                        Part::Title | Part::Text => segment.with_all(part, words)?,
                        Part::Headings | Part::Tags | Part::Comments => {
                            self.with_all_of_few(segment, part, words)?
                        }
                    };
                    Ok(docs.iter().map(|doc| (doc, 1)).collect())
                })
            }
        }
    }

    /// The pages that have all of these words in a part of which no segment lists the beginnings.
    fn with_all_of_few(
        &self,
        segment: &Segment,
        part: Part,
        words: &[Pattern],
    ) -> tantivy::Result<Docs> {
        let mut all: Option<Docs> = None;
        for word in words {
            let docs = segment.docs_of(&self.token_times(segment, part, &word.text, word.end)?);
            match &mut all {
                Some(all) => all.keep(&docs),
                None => all = Some(docs),
            }
        }
        Ok(all.unwrap_or_else(|| segment.no_docs()))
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
        match (part, end) {
            // Beginnings are found by themselves in titles and in all of a page. Of the rest the first words with that
            // beginning are taken.
            (Part::Headings | Part::Tags | Part::Comments, WordEnd::Open) => {
                let words = self.beginning_with(token)?;
                self.remembered(segment, part, what, || segment.times_of_any(part, &words))
            }
            (_, WordEnd::Whole) | (Part::Title | Part::Text, WordEnd::Open) => {
                self.remembered(segment, part, what, || segment.times(part, token, end))
            }
        }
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
        let times = Arc::new(self.read(&asked, read)?);
        let mut memory = self.memory();
        if memory.has_room(times.len()) {
            memory.times.insert(asked, Arc::clone(&times));
        } else {
            memory.without_room.insert(asked);
        }
        Ok(times)
    }

    /// Whether some page has this option of a command directly behind a word.
    pub(crate) fn has_option(&self, before: &str, option: &str) -> bool {
        let word = |(offset, text): (usize, &str)| PhraseWord {
            offset,
            pattern: Pattern {
                text: text.to_owned(),
                end: WordEnd::Whole,
            },
        };
        let words: Vec<_> = [before, option].into_iter().enumerate().map(word).collect();
        self.or_trouble(|| {
            // All files, also after the first with it: how much work it is must not say how the pages are spread over them.
            let mut is_there = false;
            for segment in &self.segments {
                is_there |= !self.sequences(segment, Part::Text, &words)?.is_empty();
            }
            Ok(is_there)
        })
    }

    /// Reads what is not remembered, and counts it as work the first time.
    fn read<T>(&self, asked: &Asked, read: impl FnOnce() -> T) -> T {
        let is_again = self.memory().without_room.contains(asked);
        if is_again {
            self.effort.again(read)
        } else {
            read()
        }
    }

    /// The pages of a segment with a word in a title that answers a typed one, with how well it does.
    pub(crate) fn in_titles(
        &self,
        segment: &Segment,
        typed: &Pattern,
        likeness: Likeness,
    ) -> tantivy::Result<Arc<Proofs>> {
        let what = What::Answer(typed.clone(), likeness);
        let asked = Asked(segment.number, Part::Title, what);
        if let Some(shares) = self.memory().in_titles.get(&asked) {
            return Ok(Arc::clone(shares));
        }
        let read = || segment.in_titles(typed, likeness);
        let shares = Arc::new(self.read(&asked, read)?);
        let mut memory = self.memory();
        if memory.has_room(shares.len()) {
            memory.in_titles.insert(asked, Arc::clone(&shares));
        } else {
            memory.without_room.insert(asked);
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
        self.effort.spend(words.len())?;
        let words: Arc<[String]> = words.into_iter().collect();
        let mut memory = self.memory();
        memory
            .beginnings
            .insert(start.to_owned(), Arc::clone(&words));
        Ok(words)
    }

    /// How much work was done so far: entries of readable pages, and places of words on them. It is the same
    /// whatever else is in the index, **but not after [`Broken::TooMuch`]**: how far a search came then depends
    /// on how the pages are spread over the files, and that depends on hidden pages too. So never show it to
    /// anybody.
    #[must_use]
    pub fn effort(&self) -> u64 {
        self.effort.spent()
    }

    /// How many files of the index are looked into. Words are looked for in each of them once for every list, so this
    /// times the lists is what a slow search is slow by. Hidden pages change it, so never show it to anybody.
    #[must_use]
    pub fn files(&self) -> usize {
        self.segments.len()
    }

    /// Counts work on readable pages.
    pub(crate) fn effort_of(&self, count: usize) -> tantivy::Result<()> {
        self.effort.spend(count)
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

    /// The words that `word` may be a misspelling of, and some that it is too different from.
    fn like(
        &self,
        look: Look,
        word: &str,
        (most, end): (Errors, WordEnd),
        first: FirstLetter,
    ) -> tantivy::Result<BTreeMap<String, u32>> {
        let term = Term::from_field_text(self.fields.text, word);
        let query = match end {
            WordEnd::Whole => FuzzyTermQuery::new(term, most.count(), true),
            WordEnd::Open => FuzzyTermQuery::new_prefix(term, most.count(), true),
        };
        let like = query.automaton()?;
        match first {
            FirstLetter::Any => self.words(look, &like),
            FirstLetter::Same => {
                let first = word.chars().next().map_or(0, char::len_utf8);
                let start = Beginning(word.get(..first).unwrap_or_default());
                self.words(look, &BeginningLike { start, word: like })
            }
        }
    }

    /// The same from the start of words. What begins like the typed word includes what is like it as a whole.
    fn like_from_start(
        &self,
        word: &str,
        (most, end): (Errors, WordEnd),
        first: FirstLetter,
    ) -> tantivy::Result<Arc<BTreeMap<String, u32>>> {
        for known in [WordEnd::Open, end] {
            let asked = (word.to_owned(), known, first);
            if let Some((errors, like)) = self.memory().like.get(&asked)
                && *errors >= most
            {
                return Ok(Arc::clone(like));
            }
        }
        let like = Arc::new(self.like(Look::FromStart, word, (most, end), first)?);
        let known = (most, Arc::clone(&like));
        let mut memory = self.memory();
        memory.like.insert((word.to_owned(), end, first), known);
        Ok(like)
    }

    /// The words that `automaton` accepts, each with the number of its pages.
    fn words<A>(&self, look: Look, automaton: &A) -> tantivy::Result<BTreeMap<String, u32>>
    where
        for<'a> &'a A: Automaton<State: Clone>,
    {
        let mut found = BTreeMap::new();
        for segment in &self.segments {
            segment.each_like(look, automaton, |token, pages| {
                if is_word_token(token) {
                    *found.entry(token.to_owned()).or_default() += pages;
                }
            })?;
        }
        Ok(found)
    }

    /// Counts the errors in words that are likely to be similar. The automata only find what may be meant. What
    /// an error is, one place decides.
    fn spelled(mut speller: Speller, like: impl Iterator<Item = (String, u32)>) -> Vec<Similar> {
        let similar = like.filter_map(|(word, pages)| {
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

    fn count_akin(&self, word: &str) -> u32 {
        self.count_all(&Form::Akin(word.to_owned()))
    }

    fn similar(&self, word: &str, most: Errors, end: WordEnd, first: FirstLetter) -> Vec<Similar> {
        let like = self.or_trouble(|| self.like_from_start(word, (most, end), first));
        let like = like.iter().map(|(word, pages)| (word.clone(), *pages));
        Self::spelled(Speller::new(word, most, end, first), like)
    }

    fn ending_with(&self, part: &str) -> Vec<(String, u32)> {
        let part = reversed(part);
        let longer = self.or_trouble(|| self.words(Look::FromEnd, &Beginning(&part)));
        let longer = longer.into_iter();
        longer
            .map(|(word, pages)| (reversed(&word), pages))
            .collect()
    }

    fn ending_like(&self, word: &str, most: Errors) -> Vec<Similar> {
        let end = reversed(word);
        let like = self
            .or_trouble(|| self.like(Look::FromEnd, &end, (most, WordEnd::Open), FirstLetter::Any));
        let like = like
            .into_iter()
            .map(|(word, pages)| (reversed(&word), pages));
        Self::spelled(Speller::of_ends(word, most), like)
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
