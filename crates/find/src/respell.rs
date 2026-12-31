//! Other spellings, for words that may be typed wrong.

use zettel_text::{INITIALS, Pattern, WordEnd, inflected, initials};

use crate::best::best;
use crate::constants::{
    COST_BEGINNING, COST_COMMON, LEAST_RARITY, MOST_FORM, ONE_ERROR, ONLY_BEGINNING,
    OTHER_FIRST_LETTER, PER_ERROR, SPELLINGS, START, TWO_ERRORS, TWO_ERRORS_IF_NEEDED,
};
use crate::evidence::{Evidence, Proof};
use crate::inside;
use crate::quality::is_long_enough;
use crate::share::Share;
use crate::split::split;
use crate::terms::{Alternative, Form, Term, Terms, is_rare};
use crate::understand::weigh;
use crate::vocabulary::{Errors, FirstLetter, Similar, Vocabulary};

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
}

/// A word that may have been meant.
struct Guess {
    found: Similar,
    /// Whether only the beginning of it was typed.
    is_beginning: bool,
    has_other_first_letter: bool,
}

/// Adds other spellings to words that no page has, and to nothing else. What was typed stays.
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
    is_changed |= shorten(&mut terms, words);
    if is_changed {
        Respelled::Changed(terms)
    } else {
        Respelled::Unchanged(terms)
    }
}

/// Lets words side by side also mean the abbreviation of them, if a page has it: a "standard operating procedure" is an
/// `sop`. Says whether there is one.
fn shorten(terms: &mut Terms, words: &dyn Vocabulary) -> bool {
    let typed = |term: &Term| term.typed.as_ref().map(|typed| typed.text.clone());
    // What is no single word ends a run of them.
    let typed = terms
        .terms
        .iter()
        .map(|term| typed(term).unwrap_or_default());
    let typed: Vec<String> = typed.collect();
    let typed: Vec<&str> = typed.iter().map(String::as_str).collect();
    let mut is_changed = false;
    for (short, run) in initials(&typed) {
        if words.count(&short, WordEnd::Whole) == 0 {
            continue;
        }
        let proof = Proof::new(Evidence::Initials, Share::ALL);
        let short = Alternative::word(short, WordEnd::Whole, proof);
        for term in terms.terms.get_mut(run).into_iter().flatten() {
            term.offer(short.clone());
            weigh(term, words);
            is_changed = true;
        }
    }
    is_changed
}

fn spellings(term: &Term, words: &dyn Vocabulary) -> Vec<Alternative> {
    let Some((typed, doubt)) = doubt(term, words) else {
        return Vec::new();
    };
    let is_word = typed.text.chars().all(char::is_alphabetic);
    let mut found = Vec::new();
    if is_word
        && doubt == Doubt::Unknown
        && let Some((begins, alternative)) = beginning(typed, words)
    {
        found.push(alternative);
        // The word is only unfinished. No guess is better than that.
        if !is_rare(begins, words.pages()) {
            return found;
        }
    }
    if doubt == Doubt::Unknown {
        found.extend(split(&typed.text, words));
    }
    if is_word && doubt == Doubt::Unknown && INITIALS.contains(&typed.text.chars().count()) {
        found.push(Alternative {
            form: Form::Initials(typed.text.clone()),
            proof: Proof::new(Evidence::Initials, Share::ALL),
        });
    }
    if is_word {
        let guesses = guesses(typed, doubt, words);
        found.extend(guesses.iter().flat_map(Guess::alternatives));
        if found.is_empty() && doubt == Doubt::Unknown {
            found = inside::respelled(typed, words);
        }
    }
    found
}

/// The typed word, if there is reason to doubt it. **A word that is on a page is never taken for a typing error**, however
/// few pages have it. Only the word as spelled counts here.
fn doubt<'t>(term: &'t Term, words: &dyn Vocabulary) -> Option<(&'t Pattern, Doubt)> {
    let typed = term.typed.as_ref().filter(|_| term.is_required())?;
    if words.count(&typed.text, typed.end) > 0 {
        return None;
    }
    let forms = inflected(&typed.text).map_or(0, |form| words.count_forms(&form));
    let doubt = if is_rare(forms, words.pages()) {
        Doubt::Unknown
    } else {
        Doubt::FormsOnly
    };
    Some((typed, doubt))
}

/// Longer words that begin with this one, although another word follows it: "passw res". Also how
/// many pages have one.
fn beginning(typed: &Pattern, words: &dyn Vocabulary) -> Option<(u32, Alternative)> {
    let is_open = typed.end == WordEnd::Open;
    if is_open || !is_long_enough(&typed.text) {
        return None;
    }
    let begins = words.count(&typed.text, WordEnd::Open);
    let proof = Proof::new(Evidence::Beginning, START);
    let alternative = Alternative::word(&typed.text, WordEnd::Open, proof);
    (begins > 0).then_some((begins, alternative))
}

/// The most likely words that `typed` is a misspelling of, the best first.
fn guesses(typed: &Pattern, doubt: Doubt, words: &dyn Vocabulary) -> Vec<Guess> {
    let length = typed.text.chars().count();
    let most = match length {
        ..ONE_ERROR => return Vec::new(),
        ONE_ERROR..TWO_ERRORS => Errors::One,
        _ => Errors::Two,
    };
    let at_worst = if doubt == Doubt::Unknown && length >= TWO_ERRORS_IF_NEEDED {
        Errors::Two
    } else {
        most
    };
    let look = |most, end, first| words.similar(&typed.text, most, end, first);
    // Looking takes long, so it is done once for both numbers of errors. The longer words come first: the
    // whole ones are among them, and are remembered.
    let same = FirstLetter::Same;
    let longer = match typed.end {
        WordEnd::Whole => Vec::new(),
        WordEnd::Open => look(at_worst, WordEnd::Open, same),
    };
    let whole = look(at_worst, WordEnd::Whole, same);
    let within = |most| guesses_within(most, typed, doubt, (&whole, &longer));
    let mut guesses = within(most);
    if guesses.is_empty() {
        guesses = within(at_worst);
    }
    if guesses.is_empty() && doubt == Doubt::Unknown {
        let whole = look(Errors::One, WordEnd::Whole, FirstLetter::Any);
        guesses = guesses_within(Errors::One, typed, doubt, (&whole, &[]));
    }
    best(guesses, SPELLINGS, |guess| {
        (guess.cost(), guess.found.word.clone())
    })
    .collect()
}

/// Those with at most so many errors, of the words that are similar as a whole or begin like that.
fn guesses_within(
    most: Errors,
    typed: &Pattern,
    doubt: Doubt,
    (whole, longer): (&[Similar], &[Similar]),
) -> Vec<Guess> {
    let is_near = |found: &&Similar| found.errors <= most;
    let whole: Vec<&Similar> = whole.iter().filter(is_near).collect();
    let is_longer = |longer: &&Similar| whole.iter().all(|whole| whole.word != longer.word);
    let longer = longer.iter().filter(is_near).filter(is_longer);
    let own_form = inflected(&typed.text);
    let is_wanted = |found: &&Similar| {
        let is_form = || own_form.is_some() && inflected(&found.word) == own_form;
        found.word.chars().all(char::is_alphabetic)
            && match doubt {
                Doubt::Unknown => true,
                Doubt::FormsOnly => is_form(),
            }
    };
    let first = typed.text.chars().next();
    let guess = |is_beginning| {
        move |found: &Similar| Guess {
            has_other_first_letter: found.word.chars().next() != first,
            found: found.clone(),
            is_beginning,
        }
    };
    let longer = longer.filter(is_wanted).map(guess(true));
    let whole = whole.iter().copied().filter(is_wanted);
    whole.map(guess(false)).chain(longer).collect()
}

impl Guess {
    /// The lower, the likelier.
    fn cost(&self) -> f64 {
        let common = f64::from(self.found.pages.max(1)).ln();
        self.sum(1.0, 0.0, COST_BEGINNING) - COST_COMMON * common
    }

    fn proof(&self) -> Proof {
        let right = Share::new(1.0 - self.sum(PER_ERROR, OTHER_FIRST_LETTER, ONLY_BEGINNING));
        Proof::new(Evidence::Respelled, right)
    }

    /// What is wrong with it, at so much for each error, another first letter, and a missing end.
    fn sum(&self, error: f64, first_letter: f64, beginning: f64) -> f64 {
        let if_so = |is_so, value| if is_so { value } else { 0.0 };
        error * f64::from(self.found.errors.count())
            + if_so(self.has_other_first_letter, first_letter)
            + if_so(self.is_beginning, beginning)
    }

    /// The word, and its other forms.
    fn alternatives(&self) -> impl Iterator<Item = Alternative> {
        let proof = self.proof();
        let word = Alternative::word(&self.found.word, WordEnd::Whole, proof);
        let forms = inflected(&self.found.word).map(|form| Alternative {
            form: Form::Stem(form),
            proof: proof.weakened(MOST_FORM),
        });
        std::iter::once(word).chain(forms)
    }
}

#[cfg(test)]
#[path = "respell_tests.rs"]
mod tests;
