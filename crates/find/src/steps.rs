//! A search, step by step. The browser and the server go through the same ones.

use zettel_text::{Pattern, TitleWord, WordEnd, title_words};

use crate::as_title::{AsTitle, Language};
use crate::constants::{ENOUGH, SPLIT};
use crate::evidence::{Evidence, Proof};
use crate::inside;
use crate::quality::{Likeness, is_number};
use crate::respell::{Respelled, respell};
use crate::score::{Accents, BodyMatch, Score, Signals, Standing, Whole, score};
use crate::stage::{Certainty, Stage};
use crate::terms::{Alternative, Form, Reading, Term, Terms, Typing};
use crate::termset::TermSet;
use crate::title::{Title, TitleMatch, match_title};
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
    /// What was typed, with its accents.
    typed: String,
}

/// What a step says of a page that it finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Judged {
    pub score: Score,
    /// How much of the query the page was found by.
    pub whole: Whole,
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
            last: None,
        }
    }

    /// The query as it is understood so far. `None` if the text is none.
    #[must_use]
    pub fn terms(&self) -> Option<&Terms> {
        self.terms.as_ref()
    }

    /// The next step that is needed after so many pages were found that are sure.
    pub fn next(&mut self, sure: usize, words: &dyn Vocabulary) -> Option<Step> {
        loop {
            let stage = match self.last {
                None => Stage::FIRST,
                Some(last) => last.next()?,
            };
            self.last = Some(stage);
            if let Some(step) = self.step(stage, sure, words) {
                return Some(step);
            }
        }
    }

    fn step(&mut self, stage: Stage, sure: usize, words: &dyn Vocabulary) -> Option<Step> {
        match stage {
            Stage::Title => self.as_title(stage, WordEnd::Whole),
            Stage::InTitle if self.language == Language::LeavesOut => {
                self.as_title(stage, WordEnd::Open)
            }
            Stage::InTitle => None,
            Stage::Typed => self.query(stage),
            Stage::InParts => {
                self.needed(stage, sure)?;
                self.terms = Some(understand_in_parts(&self.text, self.typing, words)?);
                self.query(stage)
            }
            Stage::Inside => {
                self.needed(stage, sure)?;
                let is_changed = inside::add(self.terms.as_mut()?, words);
                self.query(stage).filter(|_| is_changed)
            }
            Stage::Respelled => {
                if sure == 0 {
                    self.read_loosely(words)?;
                }
                let terms = self.terms.take()?;
                self.spelled = terms.terms.iter().map(|t| t.alternatives.len()).collect();
                let (terms, is_changed) = match respell(terms, words) {
                    Respelled::Unchanged(terms) => (terms, false),
                    Respelled::Changed(terms) => (terms, true),
                };
                self.terms = Some(terms);
                self.query(stage).filter(|_| is_changed || sure < ENOUGH)
            }
            Stage::SomeMissing => {
                self.needed(stage, sure)?;
                self.query(stage)
            }
        }
    }

    /// Nothing has what was typed as it was meant to be read. A dash may be a part of a command and exclude nothing, and
    /// words in quotes may be on a page, but not side by side.
    fn read_loosely(&mut self, words: &dyn Vocabulary) -> Option<()> {
        if self.terms.as_ref().is_some_and(excludes_an_option) {
            self.text = without_dashes(&self.text);
            self.terms = understand(&self.text, self.typing, words);
        }
        for term in &mut self.terms.as_mut()?.terms {
            loosen(term);
        }
        Some(())
    }

    fn needed(&self, stage: Stage, sure: usize) -> Option<()> {
        let terms = self.terms.as_ref()?;
        stage.is_needed(terms, sure).then_some(())
    }

    fn as_title(&self, stage: Stage, end: WordEnd) -> Option<Step> {
        let (title, terms) = AsTitle::new(&self.text, end, self.language)?;
        Some(Step {
            stage,
            terms,
            title: Some(title),
            wording: None,
            spelled: Vec::new(),
            typed: self.text.clone(),
        })
    }

    fn query(&self, stage: Stage) -> Option<Step> {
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
            | Stage::SomeMissing => Likeness::Certain,
        };
        let text = match &terms.reading {
            Reading::AsTyped => &self.text,
            Reading::OtherLayout(text) => text,
        };
        let typed = text.clone();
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
            typed,
        })
    }
}

/// Whether a dash may stand before an option of a command, as in `git push -force` and `rm -rf`: behind several words that all
/// are on pages, or behind one if it has two letters. Nobody who excludes something wants nothing to be left.
fn excludes_an_option(terms: &Terms) -> bool {
    let mut words = terms.required();
    let is_known = |term: &Term| term.pages > 0;
    let is_short = |form: &Form| match form {
        Form::Word(word) => word.text.chars().nth(2).is_none(),
        Form::Stem(_) | Form::Akin(_) | Form::Initials(_) | Form::Phrase(_) | Form::All(_) => false,
    };
    let is_command = terms.required().count() > 1 || terms.excluded.iter().all(is_short);
    !terms.excluded.is_empty() && is_command && words.all(is_known)
}

/// A text in which no dash excludes anything.
fn without_dashes(text: &str) -> String {
    let words = text.split_whitespace();
    let words = words.map(|word| word.strip_prefix('-').unwrap_or(word));
    words.collect::<Vec<_>>().join(" ")
}

/// Lets words in sequence also be anywhere on a page. A number is made of digits in their order.
fn loosen(term: &mut Term) {
    let first = term.alternatives.first().map(|first| &first.form);
    let Some(Form::Phrase(words)) = first else {
        return;
    };
    let words: Vec<Pattern> = words.iter().map(|word| word.pattern.clone()).collect();
    if words.iter().filter(|word| !is_number(&word.text)).count() > 1 {
        term.offer(Alternative {
            form: Form::All(words),
            proof: Proof::new(Evidence::Respelled, SPLIT),
        });
    }
}

/// Whether every letter is one of the first alphabet of all computers. Quotation marks are no letters.
fn is_plain(word: &str) -> bool {
    word.chars().all(|c| c.is_ascii() || !c.is_alphabetic())
}

/// Which of the required terms a page has.
struct Has {
    /// Itself.
    own: usize,
    /// Only in the title of a page above.
    above: usize,
    /// Whether each of them is certainly what was typed.
    is_sure: bool,
    /// Whether there is anything but a word like it for each of them.
    is_there: bool,
}

impl Has {
    fn new(
        terms: &Terms,
        title: &TitleMatch,
        (body, place): (Option<&BodyMatch>, TermSet),
    ) -> Self {
        let mut has = Self {
            own: 0,
            above: 0,
            is_sure: true,
            is_there: true,
        };
        for (at, term) in terms.terms.iter().enumerate() {
            if !term.is_required() {
                continue;
            }
            let in_title = title.per_term.get(at).copied().flatten();
            let in_body = body.and_then(|body| body.per_term.get(at).copied().flatten());
            let own = in_title.into_iter().chain(in_body).reduce(Proof::or);
            let is_above = place.has(at);
            has.own += usize::from(own.is_some());
            has.above += usize::from(own.is_none() && is_above);
            has.is_there &= is_above || own.is_none_or(|own| own.evidence().is_there());
            has.is_sure &= is_above || own.is_some_and(|own| own.evidence().is_sure());
        }
        has
    }
}

impl Step {
    /// The number of required terms that a page needs at least, itself or by what is above it. One of them it has to have
    /// itself.
    #[must_use]
    pub fn least(&self) -> usize {
        match self.stage {
            Stage::SomeMissing => 1,
            Stage::Title
            | Stage::InTitle
            | Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::Respelled => self.terms.required().count().max(1),
        }
    }

    /// Whether a page can be sure by this step at all.
    #[must_use]
    pub const fn certainty(&self) -> Certainty {
        match (self.stage, &self.terms.reading) {
            (Stage::Title | Stage::InTitle, _)
            | (Stage::Typed | Stage::InParts | Stage::Inside, Reading::AsTyped) => {
                Certainty::Complete
            }
            (Stage::Typed | Stage::InParts | Stage::Inside, Reading::OtherLayout(_))
            | (Stage::Respelled | Stage::SomeMissing, _) => Certainty::Guessed,
        }
    }

    /// What there is to say of a page by one of its names and its text. `None` if it is no result of this step.
    /// `title` has the words of `name`, and `place` the terms that a page above has in its title. What the query
    /// excludes is not looked at.
    #[must_use]
    pub fn judge(
        &self,
        name: &str,
        title: Title<'_>,
        (body, place): (Option<&BodyMatch>, TermSet),
        standing: Standing,
    ) -> Option<Judged> {
        let words = title.words.len();
        if self.title.as_ref().is_some_and(|t| !t.may_be(name, words)) {
            return None;
        }
        let title = match_title(&self.terms, title);
        let has = Has::new(&self.terms, &title, (body, place));
        if has.own == 0 || has.own + has.above < self.least() {
            return None;
        }
        let mut signals = Signals {
            title,
            body: body.cloned(),
            place,
            standing,
            whole: Whole::WordMissing,
            accents: self.accents(name),
        };
        let (whole, certainty) = self.verdict(&has, &signals);
        signals.whole = whole;
        Some(Judged {
            score: score(&signals, &self.terms).with(certainty),
            whole,
        })
    }

    /// Whether a name has the typed words with the accents that were typed.
    fn accents(&self, name: &str) -> Accents {
        if name.is_ascii() && self.typed.is_ascii() {
            return Accents::AsTyped;
        }
        for typed in self.typed.split_whitespace() {
            let folded = title_words(typed);
            let (mut is_there, mut is_alike) = (false, false);
            for word in name.split_whitespace() {
                let named = title_words(word);
                let texts = named.words.iter().map(TitleWord::text);
                if texts.eq(folded.words.iter().map(TitleWord::text)) {
                    is_there = true;
                    // Both are written with an accent, or both without.
                    is_alike |= is_plain(word) == is_plain(typed);
                }
            }
            if is_there && !is_alike {
                return Accents::Otherwise;
            }
        }
        Accents::AsTyped
    }

    fn verdict(&self, has: &Has, signals: &Signals) -> (Whole, Certainty) {
        if self.stage == Stage::Title {
            let whole = match signals.accents {
                Accents::AsTyped => Whole::Title,
                // Nearly what was typed: "Résumé" is no page called "Resume".
                Accents::Otherwise => Whole::AsTyped,
            };
            return (whole, Certainty::Complete);
        }
        let firm = signals.firm();
        if !has.is_there || has.own + has.above < self.terms.required().count() {
            return (Whole::WordMissing, Certainty::Guessed);
        }
        let mut required = self.terms.terms.iter().enumerate();
        if !required.all(|(at, term)| !term.is_required() || firm.has(at)) {
            return (Whole::Scattered, Certainty::Guessed);
        }
        if !has.is_sure || matches!(self.terms.reading, Reading::OtherLayout(_)) {
            return (Whole::Respelled, Certainty::Guessed);
        }
        (Whole::AsTyped, Certainty::Complete)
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
                Form::Word(_)
                | Form::Stem(_)
                | Form::Akin(_)
                | Form::Initials(_)
                | Form::Phrase(_)
                | Form::All(_) => None,
            })
        })
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
