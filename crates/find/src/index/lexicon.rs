//! The words of all titles, each stored once.

use std::collections::HashMap;
use std::hash::{BuildHasher as _, RandomState};

use zettel_text::{WordEnd, inflected};

use crate::quality::is_akin;
use crate::spelling::Speller;
use crate::vocabulary::Similar;

/// The place of a word in the lexicon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct WordId(u32);

/// The place of a row in the index.
pub(super) type Slot = u32;

/// All words, and which rows have them.
///
/// A word that no title has any more keeps its place, for the next time it is typed. It counts no
/// pages, so nothing shows that it was there.
#[derive(Debug, Default)]
pub(super) struct Lexicon {
    /// The words one after the other. One long text takes far less memory than many short ones.
    text: String,
    entries: Vec<Entry>,
    /// The words in the order of their text.
    sorted: Vec<WordId>,
    hasher: RandomState,
}

#[derive(Debug)]
struct Entry {
    start: u32,
    length: u16,
    /// Of what the word has in common with its inflections, or 0 without such. Another word can have the same number.
    form: u32,
    rows: Vec<Slot>,
}

/// Finds the words that a lexicon has while many are added, which would take too long in order.
#[derive(Debug, Default)]
pub(super) struct Known(HashMap<Box<str>, WordId>);

impl Lexicon {
    /// Adds a word if it is new.
    pub(super) fn add(&mut self, word: &str) -> WordId {
        match self.position(word) {
            Ok(id) => id,
            Err(at) => {
                let id = self.push(word);
                self.sorted.insert(at, id);
                id
            }
        }
    }

    /// Adds a word if it is new, without its place in the order. [`Self::sort`] has to follow.
    pub(super) fn add_unsorted(&mut self, word: &str, known: &mut Known) -> WordId {
        if let Some(id) = known.0.get(word) {
            return *id;
        }
        let id = self.push(word);
        known.0.insert(word.into(), id);
        id
    }

    pub(super) fn sort(&mut self) {
        let mut sorted: Vec<WordId> = self.ids().collect();
        sorted.sort_unstable_by_key(|id| self.word(*id));
        self.sorted = sorted;
    }

    fn push(&mut self, word: &str) -> WordId {
        // Neither the words of all titles nor one of them come near these limits. If they did, words
        // beyond them would be empty, and an empty word is never found.
        let place = u32::try_from(self.text.len())
            .ok()
            .zip(u16::try_from(word.len()).ok());
        let (start, length) = place.unwrap_or_default();
        if place.is_some() {
            self.text.push_str(word);
        }
        let id = WordId(u32::try_from(self.entries.len()).unwrap_or(u32::MAX));
        self.entries.push(Entry {
            start,
            length,
            form: inflected(word).map_or(0, |form| self.number_of(&form)),
            rows: Vec::new(),
        });
        id
    }

    fn number_of(&self, form: &str) -> u32 {
        let [_, _, _, _, bytes @ ..] = self.hasher.hash_one(form).to_le_bytes();
        u32::from_le_bytes(bytes).max(1)
    }

    fn entry(&self, WordId(id): WordId) -> Option<&Entry> {
        self.entries.get(usize::try_from(id).ok()?)
    }

    fn entry_mut(&mut self, WordId(id): WordId) -> Option<&mut Entry> {
        self.entries.get_mut(usize::try_from(id).ok()?)
    }

    pub(super) fn word(&self, id: WordId) -> &str {
        self.entry(id).map_or("", |entry| self.text_of(entry))
    }

    fn text_of(&self, entry: &Entry) -> &str {
        let start = usize::try_from(entry.start).unwrap_or(usize::MAX);
        let end = start.saturating_add(usize::from(entry.length));
        self.text.get(start..end).unwrap_or_default()
    }

    /// The rows that have the word, each once.
    pub(super) fn rows(&self, id: WordId) -> &[Slot] {
        self.entry(id).map_or(&[], |entry| &entry.rows)
    }

    /// Notes that a row has the word.
    pub(super) fn link(&mut self, id: WordId, row: Slot) {
        // The words of a row are linked together, so only the last one can be the same.
        if let Some(entry) = self.entry_mut(id)
            && entry.rows.last() != Some(&row)
        {
            entry.rows.push(row);
        }
    }

    pub(super) fn unlink(&mut self, id: WordId, row: Slot) {
        if let Some(entry) = self.entry_mut(id) {
            entry.rows.retain(|other| *other != row);
        }
    }

    fn ids(&self) -> impl Iterator<Item = WordId> + use<> {
        (0..u32::try_from(self.entries.len()).unwrap_or(u32::MAX)).map(WordId)
    }

    /// The words that a row has now.
    pub(super) fn words(&self) -> impl Iterator<Item = (WordId, &str)> {
        let entries = self.ids().zip(&self.entries);
        let used = entries.filter(|(_, entry)| !entry.rows.is_empty());
        used.map(|(id, entry)| (id, self.text_of(entry)))
    }

    /// The place of a word in the order, or where it would be.
    fn position(&self, word: &str) -> Result<WordId, usize> {
        let at = self.sorted.partition_point(|id| self.word(*id) < word);
        match self.sorted.get(at) {
            Some(id) if self.word(*id) == word => Ok(*id),
            _ => Err(at),
        }
    }

    /// The word itself, or for [`WordEnd::Open`] all words that begin with it.
    pub(super) fn matching(&self, word: &str, end: WordEnd) -> &[WordId] {
        let start = self.sorted.partition_point(|id| self.word(*id) < word);
        let rest = self.sorted.get(start..).unwrap_or_default();
        let is_match = |id: &WordId| match end {
            WordEnd::Whole => self.word(*id) == word,
            WordEnd::Open => self.word(*id).starts_with(word),
        };
        rest.get(..rest.partition_point(is_match))
            .unwrap_or_default()
    }

    /// How many rows have one of these words. A row counts once for each.
    pub(super) fn count(&self, ids: impl IntoIterator<Item = WordId>) -> u32 {
        let rows: usize = ids.into_iter().map(|id| self.rows(id).len()).sum();
        u32::try_from(rows).unwrap_or(u32::MAX)
    }

    pub(super) fn count_forms(&self, wanted: &str) -> u32 {
        let number = self.number_of(wanted);
        let alike = self
            .ids()
            .zip(&self.entries)
            .filter(|(_, entry)| entry.form == number);
        let forms =
            alike.filter(|(_, entry)| inflected(self.text_of(entry)).as_deref() == Some(wanted));
        self.count(forms.map(|(id, _)| id))
    }

    pub(super) fn count_akin(&self, wanted: &str) -> u32 {
        // Of a word at most its end is taken off, or exchanged.
        let shared = wanted
            .get(..wanted.len().saturating_sub(1))
            .unwrap_or(wanted);
        let near = self.matching(shared, WordEnd::Open).iter().copied();
        self.count(near.filter(|id| is_akin(self.word(*id), wanted)))
    }

    /// The words that `speller` finds errors in.
    pub(super) fn similar(&self, mut speller: Speller) -> Vec<Similar> {
        let similar = self.words().filter_map(|(id, word)| {
            let errors = speller.errors(word)?;
            Some(Similar {
                word: word.to_owned(),
                errors,
                pages: self.count([id]),
            })
        });
        similar.collect()
    }
}
