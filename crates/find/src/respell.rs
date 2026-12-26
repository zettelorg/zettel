//! Other spellings, for words that may be typed wrong.

use zettel_text::{Pattern, WordEnd, stem};

use crate::constants::{
    COST_BEGINNING, COST_COMMON, COST_FIRST_LETTER, FORM, LEAST_RARITY, MUCH_COMMONER,
    ONLY_BEGINNING, OTHER_FIRST_LETTER, PER_ERROR, SPELLINGS, STARTS,
};
use crate::share::Share;
use crate::split::split;
use crate::terms::{Alternative, Form, Term, Terms, is_rare};
use crate::understand::weigh;
use crate::vocabulary::{Errors, Similar, Vocabulary};

/// The fewest letters of a beginning that counts although another word follows it.
const SHORTEST_BEGINNING: usize = 3;
/// The fewest letters in which two errors are looked for when one explains nothing.
const SHORTEST_FOR_TWO: usize = 5;

/// What came of looking for other spellings.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum Respelled {
    /// Every word is as good as it gets.
    Unchanged(Terms),
    /// Some have more alternatives now.
    Changed(Terms),
}

/// What is wrong with a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doubt {
    /// No page has it, nor another form of it.
    Unknown,
    /// No page has it, but other forms of it are common. A better spelling of those is wanted:
    /// "insurence" has the stem of `insurance`.
    FormsOnly,
    /// This many pages have it, which is few.
    Rare(u32),
}

/// A word that may have been meant.
struct Guess {
    found: Similar,
    /// Whether only the beginning of it was typed.
    is_beginning: bool,
    has_other_first_letter: bool,
}

/// Adds other spellings to words that no page has, and to rare ones with a much more common
/// neighbour. What was typed stays.
pub fn respell(mut terms: Terms, words: &dyn Vocabulary) -> Respelled {
    let mut is_changed = false;
    for term in &mut terms.terms {
        let spellings = spellings(term, words);
        if spellings.is_empty() {
            continue;
        }
        is_changed = true;
        for spelling in spellings {
            term.offer(spelling);
        }
        weigh(term, words);
        term.rarity = term.rarity.at_least(LEAST_RARITY);
    }
    if is_changed {
        Respelled::Changed(terms)
    } else {
        Respelled::Unchanged(terms)
    }
}

fn spellings(term: &Term, words: &dyn Vocabulary) -> Vec<Alternative> {
    let Some((typed, doubt)) = doubt(term, words) else {
        return Vec::new();
    };
    let is_word = typed.text.chars().all(char::is_alphabetic);
    let mut found = Vec::new();
    if is_word && let Some((begins, alternative)) = beginning(typed, doubt, words) {
        found.push(alternative);
        // The word is only unfinished. No guess is better than that.
        if doubt == Doubt::Unknown && !is_rare(begins, words.pages()) {
            return found;
        }
    }
    if doubt == Doubt::Unknown {
        found.extend(split(&typed.text, words));
    }
    if is_word {
        let guesses = guesses(typed, doubt, words);
        found.extend(guesses.iter().flat_map(Guess::alternatives));
    }
    found
}

/// The typed word, if there is reason to doubt it. Only the word as spelled counts here.
fn doubt<'t>(term: &'t Term, words: &dyn Vocabulary) -> Option<(&'t Pattern, Doubt)> {
    let typed = term.typed.as_ref()?;
    let doubt = match words.count(&typed.text, typed.end) {
        0 if is_rare(term.pages, words.pages()) => Doubt::Unknown,
        0 => Doubt::FormsOnly,
        pages if is_rare(pages, words.pages()) => Doubt::Rare(pages),
        _ => return None,
    };
    Some((typed, doubt))
}

/// Longer words that begin with this one, although another word follows it: "passw res". Also how
/// many pages have one.
fn beginning(typed: &Pattern, doubt: Doubt, words: &dyn Vocabulary) -> Option<(u32, Alternative)> {
    let own = match doubt {
        Doubt::Unknown => 0,
        Doubt::Rare(pages) => pages,
        Doubt::FormsOnly => return None,
    };
    let is_open = typed.end == WordEnd::Open;
    if is_open || typed.text.chars().count() < SHORTEST_BEGINNING {
        return None;
    }
    let begins = words.count(&typed.text, WordEnd::Open);
    let alternative = Alternative::word(&typed.text, WordEnd::Open, STARTS);
    (begins > own).then_some((begins, alternative))
}

/// The most likely words that `typed` is a misspelling of, the best first.
fn guesses(typed: &Pattern, doubt: Doubt, words: &dyn Vocabulary) -> Vec<Guess> {
    let length = typed.text.chars().count();
    let most = match length {
        0..=3 => return Vec::new(),
        4..=7 => Errors::One,
        _ => Errors::Two,
    };
    let mut guesses = guesses_within(most, typed, doubt, words);
    if guesses.is_empty() && doubt == Doubt::Unknown && length >= SHORTEST_FOR_TWO {
        guesses = guesses_within(Errors::Two, typed, doubt, words);
    }
    guesses.sort_unstable_by(|a, b| {
        let by_cost = a.cost().total_cmp(&b.cost());
        by_cost.then_with(|| a.found.word.cmp(&b.found.word))
    });
    guesses.truncate(SPELLINGS);
    guesses
}

fn guesses_within(
    most: Errors,
    typed: &Pattern,
    doubt: Doubt,
    words: &dyn Vocabulary,
) -> Vec<Guess> {
    let whole = match doubt {
        Doubt::Unknown | Doubt::FormsOnly => words.similar(&typed.text, most, WordEnd::Whole),
        Doubt::Rare(_) => words.similar(&typed.text, Errors::One, WordEnd::Whole),
    };
    let longer = match (doubt, typed.end) {
        (Doubt::Rare(_), _) | (_, WordEnd::Whole) => Vec::new(),
        (Doubt::Unknown | Doubt::FormsOnly, WordEnd::Open) => {
            let mut longer = words.similar(&typed.text, most, WordEnd::Open);
            longer.retain(|longer| whole.iter().all(|whole| whole.word != longer.word));
            longer
        }
    };
    let own_stem = stem(&typed.text);
    let is_wanted = |found: &Similar| {
        let is_form = || own_stem.is_some() && stem(&found.word) == own_stem;
        found.word.chars().all(char::is_alphabetic)
            && match doubt {
                Doubt::Unknown => true,
                Doubt::FormsOnly => is_form(),
                Doubt::Rare(pages) => {
                    found.pages >= pages.saturating_mul(MUCH_COMMONER) && !is_form()
                }
            }
    };
    let first = typed.text.chars().next();
    let guess = |is_beginning| {
        move |found: Similar| Guess {
            has_other_first_letter: found.word.chars().next() != first,
            found,
            is_beginning,
        }
    };
    let whole = whole.into_iter().filter(is_wanted).map(guess(false));
    whole
        .chain(longer.into_iter().filter(is_wanted).map(guess(true)))
        .collect()
}

impl Guess {
    /// The lower, the likelier.
    fn cost(&self) -> f64 {
        let common = f64::from(self.found.pages.max(1)).ln();
        self.sum([1.0, COST_FIRST_LETTER, COST_BEGINNING]) - COST_COMMON * common
    }

    fn credit(&self) -> Share {
        Share::new(1.0 - self.sum([PER_ERROR, OTHER_FIRST_LETTER, ONLY_BEGINNING]))
    }

    /// What is wrong with it, at so much for each error, another first letter, and a missing end.
    fn sum(&self, [error, first_letter, beginning]: [f64; 3]) -> f64 {
        let if_so = |is_so, value| if is_so { value } else { 0.0 };
        error * f64::from(self.found.errors.count())
            + if_so(self.has_other_first_letter, first_letter)
            + if_so(self.is_beginning, beginning)
    }

    /// The word, and its other forms.
    fn alternatives(&self) -> impl Iterator<Item = Alternative> {
        let credit = self.credit();
        let word = Alternative::word(&self.found.word, WordEnd::Whole, credit);
        let forms = stem(&self.found.word).map(|stem| Alternative {
            form: Form::Stem(stem),
            credit: credit.times(FORM),
        });
        std::iter::once(word).chain(forms)
    }
}

#[cfg(test)]
#[path = "respell_tests.rs"]
mod tests;
