//! What must exist, kept apart from everything that is tested.

use std::collections::BTreeSet;

use super::browser::Effects;

/// Every word that is typed is different, so a word says whose edit it was.
#[derive(Debug, Default)]
pub(crate) struct Oracle {
    next: u32,
    pub(crate) typed: BTreeSet<String>,
    /// Somebody was told that these are saved.
    pub(crate) saved: BTreeSet<String>,
    /// Somebody saw these and deleted them.
    pub(crate) deleted: BTreeSet<String>,
    /// These may be missing because somebody was told so, or did it: shown for copying, a page closed
    /// over the warning, a backup restored.
    pub(crate) given_up: BTreeSet<String>,
}

impl Oracle {
    pub(crate) fn word(&mut self) -> String {
        self.next += 1;
        let word = format!("w{};", self.next);
        self.typed.insert(word.clone());
        word
    }

    pub(crate) fn note(&mut self, effects: &Effects) {
        self.given_up.extend(effects.offered.iter().cloned());
        self.saved.extend(effects.confirmed.iter().cloned());
    }

    fn missing(&self, words: &BTreeSet<String>, text: &str) -> Vec<String> {
        let excused =
            |word: &&String| self.deleted.contains(*word) || self.given_up.contains(*word);
        let words = words.iter().filter(|word| !excused(word));
        words
            .filter(|word| !text.contains(word.as_str()))
            .cloned()
            .collect()
    }

    /// What was called saved is in the database, at any moment.
    pub(crate) fn check_saved(&self, text: &str) -> Result<(), String> {
        match &self.missing(&self.saved, text)[..] {
            [] => Ok(()),
            lost => Err(format!("called saved and not stored: {lost:?} in {text:?}")),
        }
    }

    /// In the end, everything is.
    pub(crate) fn check_all(&self, text: &str) -> Result<(), String> {
        match &self.missing(&self.typed, text)[..] {
            [] => Ok(()),
            lost => Err(format!("lost: {lost:?} in {text:?}")),
        }
    }

    /// The database is back at an earlier state. What it lacks now, somebody decided to lose.
    pub(crate) fn restored(&mut self, text: &str, unsaved: &BTreeSet<String>) {
        let gone = self
            .typed
            .iter()
            .filter(|word| !text.contains(word.as_str()));
        let gone: Vec<_> = gone
            .filter(|word| !unsaved.contains(*word))
            .cloned()
            .collect();
        self.given_up.extend(gone);
    }
}
