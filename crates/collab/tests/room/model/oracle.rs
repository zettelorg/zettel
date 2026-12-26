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
    /// Programs have asked to take these away, having read them, and are not answered yet. Each as often as
    /// somebody has asked.
    taken: Vec<String>,
}

impl Oracle {
    pub(crate) fn word(&mut self) -> String {
        self.next += 1;
        self.typing(format!("w{};", self.next))
    }

    /// A word that has no letter in common with any of those, where it begins and where it ends. A text is
    /// changed by letters, so the other two could stay when it takes the place of one, and it would be in
    /// pieces when somebody deletes that one without having seen this.
    pub(crate) fn correction(&mut self) -> String {
        self.next += 1;
        self.typing(format!("v{},", self.next))
    }

    fn typing(&mut self, word: String) -> String {
        self.typed.insert(word.clone());
        word
    }

    /// Whether somebody who saw this word has deleted it, whether that is stored or not.
    pub(crate) fn is_taken_away(&self, word: &str) -> bool {
        self.deleted.contains(word) || self.taken.iter().any(|taken| taken == word)
    }

    /// A program asks to take these words away.
    pub(crate) fn take(&mut self, words: &[String]) {
        self.taken.extend(words.iter().cloned());
    }

    /// They are gone, or they were left where they are.
    pub(crate) fn taken(&mut self, words: Vec<String>, is_done: bool) {
        for word in &words {
            let asked = self.taken.iter().position(|taken| taken == word);
            asked.map(|asked| self.taken.swap_remove(asked));
        }
        if is_done {
            self.deleted.extend(words);
        }
    }

    pub(crate) fn note(&mut self, effects: &Effects) {
        self.given_up.extend(effects.offered.iter().cloned());
        self.saved.extend(effects.confirmed.iter().cloned());
    }

    fn missing(&self, words: &BTreeSet<String>, text: &str) -> Vec<String> {
        let excused =
            |word: &&String| self.is_taken_away(word) || self.given_up.contains(word.as_str());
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
