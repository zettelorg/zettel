//! A model for the tests of whoever works with one. It takes no files and no time, and gives the same on every machine.
//!
//! Two texts are as near as they have words together, whatever their order. That is not what a word means, so a test
//! says which words mean the same:
//!
//! ```
//! use zettel_embed::{Embed as _, Read};
//! use zettel_embed_mock::MockModel;
//! use zettel_meaning::cut;
//!
//! # fn main() -> Result<(), zettel_embed::NoVector> {
//! let model = MockModel::new().same(&["ill", "sick"]);
//! let asked = model.query("sick")?;
//! for piece in cut("ill", []) {
//!     let Read::Whole(passage) = model.passage(&piece.said())? else { continue };
//!     assert!(asked.cosine(&passage) > Some(0.99));
//! }
//! # Ok(())
//! # }
//! ```
//!
//! It is never a dependency of the program.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use sha2::{Digest as _, Sha256};
use zettel_embed::{Embed, NoVector, Read};
use zettel_meaning::{MadeBy, PassageVector, QueryVector, Said, Size};

#[derive(Debug)]
pub struct MockModel {
    name: String,
    same: Vec<Vec<String>>,
    failing: Option<String>,
    /// How many words it reads at once.
    most: Option<usize>,
    passages: AtomicUsize,
    queries: AtomicUsize,
    /// Whether questions wait, and whoever does.
    is_shut: Mutex<bool>,
    opened: Condvar,
}

impl Default for MockModel {
    fn default() -> Self {
        Self::named("mock")
    }
}

impl MockModel {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Another model: what one has made is of no use for the other.
    #[must_use]
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            same: Vec::new(),
            failing: None,
            most: None,
            passages: AtomicUsize::new(0),
            queries: AtomicUsize::new(0),
            is_shut: Mutex::new(false),
            opened: Condvar::new(),
        }
    }

    /// These words mean the same.
    #[must_use]
    pub fn same(mut self, words: &[&str]) -> Self {
        let words = words.iter().map(|word| word.to_lowercase());
        self.same.push(words.collect());
        self
    }

    /// There are no numbers for a text with this word.
    #[must_use]
    pub fn failing_at(mut self, word: &str) -> Self {
        self.failing = Some(word.to_lowercase());
        self
    }

    /// It reads so many words at once.
    #[must_use]
    pub fn reading_at_most(mut self, words: usize) -> Self {
        self.most = Some(words);
        self
    }

    fn is_shut(&self) -> MutexGuard<'_, bool> {
        self.is_shut.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Questions wait from now on, until [`Self::open`]. Pages are read all the same, once the place is free.
    pub fn shut(&self) {
        *self.is_shut() = true;
    }

    pub fn open(&self) {
        *self.is_shut() = false;
        self.opened.notify_all();
    }

    /// How many pieces it was asked for: to see that one that says the same is not read again.
    #[must_use]
    pub fn passages(&self) -> usize {
        self.passages.load(Ordering::SeqCst)
    }

    /// How many questions it was asked.
    #[must_use]
    pub fn queries(&self) -> usize {
        self.queries.load(Ordering::SeqCst)
    }

    /// A direction for each word, and their sum for a text.
    fn numbers(&self, text: &str) -> Result<Vec<f32>, NoVector> {
        let text = text.to_lowercase();
        let words = text.split(|c: char| !c.is_alphanumeric());
        let mut sum = vec![0.0; Size::BUILT_IN.numbers()];
        // So that a text without a word has a direction as well.
        sum[0] = 0.01;
        for word in words.filter(|word| !word.is_empty()) {
            if self.failing.as_deref() == Some(word) {
                return Err(NoVector::Failed(format!("the test has it fail at {word}")));
            }
            let mut same = self.same.iter();
            let known = same.find(|words| words.iter().any(|same| same == word));
            let meaning = known
                .and_then(|words| words.first())
                .map_or(word, String::as_str);
            for (sum, number) in sum.iter_mut().zip(direction(meaning)) {
                *sum += number;
            }
        }
        Ok(sum)
    }
}

/// Two of them have hardly anything in common.
fn direction(word: &str) -> impl Iterator<Item = f32> {
    let parts = (0..12_u8).map(move |part| Sha256::digest([word.as_bytes(), &[part]].concat()));
    parts.flat_map(|hash| <[u8; 32]>::from(hash).map(|byte| f32::from(byte) - 127.5))
}

impl Embed for MockModel {
    fn made_by(&self) -> MadeBy {
        MadeBy::model(Size::BUILT_IN, &[&self.name])
    }

    fn passage(&self, said: &Said) -> Result<Read, NoVector> {
        self.passages.fetch_add(1, Ordering::SeqCst);
        let said = said.to_string();
        if self
            .most
            .is_some_and(|most| said.split_whitespace().count() > most)
        {
            return Ok(Read::TooLong);
        }
        let passage = PassageVector::of(self.made_by(), &self.numbers(&said)?)?;
        Ok(Read::Whole(Box::new(passage)))
    }

    fn query(&self, asked: &str) -> Result<QueryVector, NoVector> {
        self.queries.fetch_add(1, Ordering::SeqCst);
        let open = self.opened.wait_while(self.is_shut(), |is_shut| *is_shut);
        drop(open);
        Ok(QueryVector::of(self.made_by(), &self.numbers(asked)?)?)
    }
}

#[cfg(test)]
mod tests {
    use zettel_meaning::cut;

    use super::*;

    fn near(model: &MockModel, asked: &str, title: &str) -> f32 {
        let piece = cut(title, []).next().unwrap();
        let asked = model.query(asked).unwrap();
        match model.passage(&piece.said()).unwrap() {
            Read::Whole(passage) => asked.cosine(&passage).unwrap(),
            Read::TooLong => panic!("a title is short"),
        }
    }

    #[test]
    fn it_knows_what_it_was_told() {
        let model = MockModel::new().same(&["Ill", "sick"]).failing_at("Bad");
        assert!(near(&model, "calling in sick", "calling in ILL") > 0.999);
        assert!(near(&model, "calling in sick", "calling in well") > 0.5);
        assert!(near(&model, "soup", "bread").abs() < 0.3);
        assert!(model.query("a bad day").is_err());
        assert!(model.query("").is_ok());
        assert_eq!((model.passages(), model.queries()), (3, 5));
        assert_ne!(model.made_by(), MockModel::named("other").made_by());
    }
}
