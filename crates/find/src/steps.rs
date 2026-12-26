//! A search, step by step. The browser and the server go through the same ones.

use zettel_text::WordEnd;

use crate::as_title::{AsTitle, Language};
use crate::constants::ENOUGH;
use crate::inside;
use crate::quality::Likeness;
use crate::respell::{Respelled, doubted, respell};
use crate::score::{BodyMatch, Score, Signals, Standing, score};
use crate::stage::{Certainty, Stage};
use crate::terms::{Form, Reading, Terms, Typing};
use crate::title::{Title, match_title};
use crate::understand::{understand, understand_in_parts};
use crate::vocabulary::Vocabulary;
use crate::wording::Wording;

/// What is left to try for a text. Each step allows more than the one before.
#[derive(Debug)]
pub struct Steps {
    text: String,
    typing: Typing,
    language: Language,
    /// The text as a query, if there is one, with what earlier steps added.
    terms: Option<Terms>,
    /// The number of alternatives that each term had before other spellings were added.
    spelled: Vec<usize>,
    /// The pages found with every word as typed.
    as_typed: usize,
    last: Option<Stage>,
}

/// One step: what to look for, and how much of it a page must have.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub stage: Stage,
    pub terms: Terms,
    /// Set if the text is read as a title.
    title: Option<AsTitle>,
    /// The text word for word, if it is long enough to have a wording.
    pub wording: Option<Wording>,
    spelled: Vec<usize>,
    /// The places of required terms that may be misspelled, although some page has them. If somebody made the
    /// same mistake in a text, that page is no better than those with the right word. A title is written with
    /// more care.
    doubted: Vec<usize>,
}

/// A word that may have been meant instead of a typed one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spelling<'s> {
    pub typed: &'s str,
    pub word: &'s str,
}

impl Steps {
    #[must_use]
    pub fn new(text: &str, typing: Typing, words: &dyn Vocabulary) -> Self {
        let terms = understand(text, typing, words);
        let is_all_read = terms
            .as_ref()
            .is_some_and(|terms| terms.excluded.is_empty());
        Self {
            text: text.to_owned(),
            typing,
            language: if is_all_read {
                Language::ReadsAll
            } else {
                Language::LeavesOut
            },
            terms,
            spelled: Vec::new(),
            as_typed: 0,
            last: None,
        }
    }

    /// The query as it is understood so far. `None` if the text is none.
    #[must_use]
    pub fn terms(&self) -> Option<&Terms> {
        self.terms.as_ref()
    }

    /// The next step that is needed after `found` pages were found.
    pub fn next(&mut self, found: usize, words: &dyn Vocabulary) -> Option<Step> {
        loop {
            let stage = match self.last {
                None => Stage::FIRST,
                Some(last) => last.next()?,
            };
            self.last = Some(stage);
            if let Some(step) = self.step(stage, found, words) {
                return Some(step);
            }
        }
    }

    fn step(&mut self, stage: Stage, found: usize, words: &dyn Vocabulary) -> Option<Step> {
        match stage {
            Stage::Title => self.as_title(stage, WordEnd::Whole),
            Stage::InTitle if self.language == Language::LeavesOut => {
                self.as_title(stage, WordEnd::Open)
            }
            Stage::InTitle => None,
            Stage::Typed => self.query(stage, words),
            Stage::InParts => {
                self.needed(stage, found)?;
                self.terms = Some(understand_in_parts(&self.text, self.typing, words)?);
                self.query(stage, words)
            }
            Stage::Inside => {
                self.needed(stage, found)?;
                let is_changed = inside::add(self.terms.as_mut()?, words);
                self.query(stage, words).filter(|_| is_changed)
            }
            Stage::Respelled => {
                self.as_typed = found;
                let terms = self.terms.take()?;
                self.spelled = terms.terms.iter().map(|t| t.alternatives.len()).collect();
                let (terms, is_changed) = match respell(terms, words) {
                    Respelled::Unchanged(terms) => (terms, false),
                    Respelled::Changed(terms) => (terms, true),
                };
                self.terms = Some(terms);
                self.query(stage, words)
                    .filter(|_| is_changed || found < ENOUGH)
            }
            Stage::OneDropped => {
                self.needed(stage, self.as_typed)?;
                self.query(stage, words)
            }
            Stage::TwoDropped => {
                self.needed(stage, found)?;
                self.query(stage, words)
            }
            // Behind a page with every word, those with one of them would only be in the way.
            Stage::Rarest if self.as_typed > 0 => None,
            Stage::Rarest => {
                self.needed(stage, found)?;
                self.query(stage, words)
            }
        }
    }

    fn needed(&self, stage: Stage, found: usize) -> Option<()> {
        let terms = self.terms.as_ref()?;
        stage.is_needed(terms, found).then_some(())
    }

    fn as_title(&self, stage: Stage, end: WordEnd) -> Option<Step> {
        let (title, terms) = AsTitle::new(&self.text, end, self.language)?;
        Some(Step {
            stage,
            terms,
            title: Some(title),
            wording: None,
            spelled: Vec::new(),
            doubted: Vec::new(),
        })
    }

    fn query(&self, stage: Stage, words: &dyn Vocabulary) -> Option<Step> {
        let mut terms = self.terms.clone()?;
        // Only this step guesses at words. Those before are for what was typed, and those after give up a
        // word already: with a guess at the others too, any page would do.
        terms.likeness = match stage {
            Stage::Respelled => Likeness::Guessed,
            Stage::Title
            | Stage::InTitle
            | Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::OneDropped
            | Stage::TwoDropped
            | Stage::Rarest => Likeness::Certain,
        };
        let doubted = match stage.certainty(&terms.reading) {
            Certainty::Complete => doubted(&terms, words),
            Certainty::Guessed => Vec::new(),
        };
        let text = match &terms.reading {
            Reading::AsTyped => &self.text,
            Reading::OtherLayout(text) => text,
        };
        Some(Step {
            stage,
            wording: match (stage, self.language) {
                (Stage::Typed, Language::ReadsAll) => Wording::new(text, self.typing, &terms),
                // Later steps guess, and a run in a page that was guessed says little.
                (_, Language::ReadsAll | Language::LeavesOut) => None,
            },
            terms,
            title: None,
            spelled: self.spelled.clone(),
            doubted,
        })
    }
}

impl Step {
    /// The number of required terms that a page needs at least. Once words may be missing, those that no
    /// page has are not asked for: only they would be left out then.
    #[must_use]
    pub fn least(&self) -> usize {
        let required = self.terms.required();
        let known = self.terms.required().filter(|term| term.pages > 0);
        let least = match self.stage.missing() {
            0 => required.count(),
            missing => known.count().min(required.count().saturating_sub(missing)),
        };
        least.max(1)
    }

    /// How sure it is that the pages of this step are what was asked for.
    #[must_use]
    pub const fn certainty(&self) -> Certainty {
        self.stage.certainty(&self.terms.reading)
    }

    /// The score of a page by one of its names and its text. `None` if it is no result of this step.
    /// `title` has the words of `name`. What the query excludes is not looked at.
    #[must_use]
    pub fn judge(
        &self,
        name: &str,
        title: Title<'_>,
        body: Option<&BodyMatch>,
        standing: Standing,
    ) -> Option<Score> {
        let words = title.words.len();
        if self.title.as_ref().is_some_and(|t| !t.may_be(name, words)) {
            return None;
        }
        let title = match_title(&self.terms, title);
        let has = |at: usize| {
            let in_title = title.per_term.get(at);
            let in_body = body.and_then(|body| body.per_term.get(at));
            in_title
                .into_iter()
                .chain(in_body)
                .any(|share| !share.is_none())
        };
        let terms = self.terms.terms.iter().enumerate();
        let found = terms.filter(|(at, term)| term.is_required() && has(*at));
        if found.count() < self.least() {
            return None;
        }
        let is_named = |at: &usize| {
            title
                .per_term
                .get(*at)
                .is_some_and(|share| !share.is_none())
        };
        let certainty = if self.doubted.iter().all(is_named) {
            self.certainty()
        } else {
            Certainty::Guessed
        };
        let signals = Signals {
            title,
            body: body.cloned(),
            standing,
            whole: self.stage.whole(&self.terms),
        };
        Some(score(&signals, &self.terms).with(certainty))
    }

    /// The words that may have been meant instead of what was typed.
    pub fn spellings(&self) -> impl Iterator<Item = Spelling<'_>> {
        let spelled = self.terms.terms.iter().zip(&self.spelled);
        spelled.flat_map(|(term, typed)| {
            let added = term.alternatives.iter().skip(*typed);
            added.filter_map(|alternative| match &alternative.form {
                Form::Word(word) if word.end == WordEnd::Whole => Some(Spelling {
                    typed: &term.typed.as_ref()?.text,
                    word: &word.text,
                }),
                Form::Word(_) | Form::Stem(_) | Form::Phrase(_) | Form::All(_) => None,
            })
        })
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
