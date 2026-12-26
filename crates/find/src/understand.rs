//! From what somebody typed to what it may mean.

use zettel_text::{LastWord, ParsedQuery, Pattern, QueryTerm, Quoting, WordEnd, parse_query, stem};

use crate::constants::{FORM, NUMBER_PREFIX, PREFIX, TERMS};
use crate::quality::is_number;
use crate::share::Share;
use crate::terms::{Alternative, Form, Rarity, Reading, Term, Terms, Typing};
use crate::vocabulary::{Vocabulary, count_form};
use crate::{dates, joined, layout, numbers};

/// Reads a query. Each typed word becomes a term with alternatives that all mean the same: its other
/// forms, spellings of numbers and dates, and the word it makes with its neighbour. `None` if there
/// is nothing to look for.
///
/// What was typed always stays one of the alternatives. The one exception is a text without a single
/// known word that makes sense on another keyboard layout; [`Terms::reading`] then says how it was
/// read.
pub fn understand(text: &str, typing: Typing, words: &dyn Vocabulary) -> Option<Terms> {
    let typed = read(text, typing, words)?;
    let is_known = |term: &Term| term.pages > 0;
    if typed.terms.iter().any(is_known) {
        return Some(typed);
    }
    let swapped = layout::other(text)
        .and_then(|other| Some((read(&other, typing, words)?, other)))
        .filter(|(terms, _)| terms.terms.iter().all(is_known));
    Some(match swapped {
        Some((terms, other)) => Terms {
            reading: Reading::OtherLayout(other),
            ..terms
        },
        None => typed,
    })
}

fn read(text: &str, typing: Typing, words: &dyn Vocabulary) -> Option<Terms> {
    let last_word = match typing {
        Typing::InProgress => LastWord::InProgress,
        Typing::Finished => LastWord::Complete,
    };
    let ParsedQuery::Search(query) = parse_query(text, last_word) else {
        return None;
    };
    let typed = query.terms();
    let mut terms: Vec<Term> = typed.iter().map(|typed| term(typed, words)).collect();
    for (term, typed) in terms.iter_mut().zip(&typed) {
        numbers::add(term, typed);
    }
    dates::add(&mut terms, &typed);
    joined::add(&mut terms, words);
    for term in &mut terms {
        weigh(term, words);
    }
    keep_rarest(&mut terms);
    Some(Terms {
        terms,
        excluded: query.excluded().iter().map(as_typed).collect(),
        reading: Reading::AsTyped,
    })
}

/// The term with what was typed, and other forms of a plain word.
fn term(typed: &QueryTerm, words: &dyn Vocabulary) -> Term {
    let mut term = Term {
        typed: match typed.quoting {
            Quoting::Plain => typed.single().cloned(),
            Quoting::Quoted => None,
        },
        alternatives: Vec::new(),
        pages: 0,
        rarity: Rarity::new(0, 0),
    };
    match typed.single() {
        Some(word) => {
            let is_whole_number =
                is_number(&word.text) && words.count(&word.text, WordEnd::Whole) > 0;
            let open = if is_whole_number {
                NUMBER_PREFIX
            } else {
                PREFIX
            };
            offer_word(&mut term, word, Share::ALL, open);
        }
        None => term.offer(Alternative {
            form: as_typed(typed),
            credit: Share::ALL,
        }),
    }
    if let Some(joined) = &typed.joined {
        offer_word(&mut term, joined, Share::ALL, PREFIX);
    }
    if let Some(stem) = term.typed.as_ref().and_then(|word| stem(&word.text)) {
        term.offer(Alternative {
            form: Form::Stem(stem),
            credit: FORM,
        });
    }
    term
}

/// Offers a word, and if it may go on, for less also what begins with it.
pub(crate) fn offer_word(term: &mut Term, word: &Pattern, credit: Share, open: Share) {
    term.offer(Alternative::word(&word.text, WordEnd::Whole, credit));
    match word.end {
        WordEnd::Whole => {}
        WordEnd::Open => {
            let credit = credit.times(open);
            term.offer(Alternative::word(&word.text, WordEnd::Open, credit));
        }
    }
}

fn as_typed(typed: &QueryTerm) -> Form {
    match typed.single() {
        Some(word) => Form::Word(word.clone()),
        None => Form::Phrase(typed.words.clone()),
    }
}

/// Counts the pages of a term, by its most common alternative.
pub(crate) fn weigh(term: &mut Term, words: &dyn Vocabulary) {
    let counts = term.alternatives.iter();
    let counts = counts.map(|alternative| count_form(&alternative.form, words));
    term.pages = counts.max().unwrap_or(0);
    term.rarity = Rarity::new(term.pages, words.pages());
}

/// Leaves out the most common of too many terms. The others stay in order.
fn keep_rarest(terms: &mut Vec<Term>) {
    if terms.len() <= TERMS {
        return;
    }
    let mut by_rarity: Vec<usize> = (0..terms.len()).collect();
    by_rarity.sort_by_key(|at| terms.get(*at).map(|term| term.pages));
    let kept = by_rarity.get(..TERMS).unwrap_or_default();
    let mut at = 0;
    terms.retain(|_| {
        let is_kept = kept.contains(&at);
        at += 1;
        is_kept
    });
}

#[cfg(test)]
#[path = "understand_tests.rs"]
mod tests;
