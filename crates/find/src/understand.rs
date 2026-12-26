//! From what somebody typed to what it may mean.

use zettel_text::{
    LastWord, Need, ParsedQuery, Pattern, PhraseWord, QueryTerm, Quoting, WordEnd, parse_query,
    stem,
};

use crate::constants::{FORM, NUMBER_PREFIX, PREFIX, TERMS};
use crate::quality::{Likeness, is_number};
use crate::share::Share;
use crate::terms::{Alternative, Form, Rarity, Reading, Term, Terms, Typing};
use crate::vocabulary::{Vocabulary, count_form};
use crate::{compounds, dates, joined, layout, numbers, umlauts};

/// Reads a query. Each typed word becomes a term with alternatives that all mean the same: its other
/// forms, spellings of numbers and dates, and the word it makes with its neighbour. `None` if there
/// is nothing to look for.
///
/// What was typed always stays one of the alternatives, with two exceptions. A text without a single
/// known word may make sense on another keyboard layout; [`Terms::reading`] then says how it was read.
/// And an unknown word with `ae`, `oe` or `ue` is read with the umlaut.
pub fn understand(text: &str, typing: Typing, words: &dyn Vocabulary) -> Option<Terms> {
    on_either_layout(text, |text| read(text, typing, words, Compounds::Whole))
}

/// Reads a query that has a compound such as "postgres-upgrade" as if its parts had been typed apart,
/// for when too little is found with them side by side. `None` if it has none.
pub fn understand_in_parts(text: &str, typing: Typing, words: &dyn Vocabulary) -> Option<Terms> {
    on_either_layout(text, |text| read(text, typing, words, Compounds::InParts))
}

/// What to do with a compound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compounds {
    Whole,
    InParts,
}

/// Reads the text as it is, or if that has no known word, as the same keys write it on the other
/// keyboard layout.
fn on_either_layout(text: &str, read: impl Fn(&str) -> Option<Terms>) -> Option<Terms> {
    let typed = read(text)?;
    let is_known = |term: &Term| term.pages > 0;
    if typed.required().any(is_known) {
        return Some(typed);
    }
    let swapped = layout::other(text)
        .and_then(|other| Some((read(&other)?, other)))
        .filter(|(terms, _)| terms.required().all(is_known));
    Some(match swapped {
        Some((terms, other)) => Terms {
            reading: Reading::OtherLayout(other),
            ..terms
        },
        None => typed,
    })
}

fn read(text: &str, typing: Typing, words: &dyn Vocabulary, compounds: Compounds) -> Option<Terms> {
    let last_word = match typing {
        Typing::InProgress => LastWord::InProgress,
        Typing::Finished => LastWord::Complete,
    };
    let ParsedQuery::Search(query) = parse_query(text, last_word) else {
        return None;
    };
    let mut typed = query.terms();
    if compounds == Compounds::InParts {
        let whole = typed.len();
        let parts = |typed: QueryTerm| compounds::parts(&typed).unwrap_or_else(|| vec![typed]);
        typed = typed.into_iter().flat_map(parts).collect();
        if typed.len() == whole {
            return None;
        }
    }
    for typed in &mut typed {
        read_umlauts(typed, words);
    }
    let mut terms: Vec<Term> = typed.iter().map(|typed| term(typed, words)).collect();
    for (term, typed) in terms.iter_mut().zip(&typed) {
        numbers::add(term, typed);
        compounds::add(term);
    }
    dates::add(&mut terms, &typed, text, words);
    joined::add(&mut terms, words);
    for term in &mut terms {
        weigh(term, words);
    }
    keep_rarest(&mut terms);
    Some(Terms {
        terms,
        excluded: query.excluded().iter().map(as_typed).collect(),
        reading: Reading::AsTyped,
        likeness: Likeness::Certain,
    })
}

/// Puts the umlauts back into a word that no page has as it was typed.
fn read_umlauts(typed: &mut QueryTerm, words: &dyn Vocabulary) {
    if typed.quoting == Quoting::Plain
        && let [word] = typed.words.as_mut_slice()
        && let Some(read) = umlauts::read(&word.pattern.text)
        && words.count(&word.pattern.text, WordEnd::Open) == 0
    {
        word.pattern.text = read;
    }
}

/// The term with what was typed, and other forms of a plain word.
fn term(typed: &QueryTerm, words: &dyn Vocabulary) -> Term {
    let mut term = Term {
        typed: match typed.quoting {
            Quoting::Plain => typed.single().cloned(),
            Quoting::Quoted => None,
        },
        alternatives: Vec::new(),
        need: typed.need,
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
        None => offer_phrase(&mut term, &typed.words, Share::ALL),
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

/// Offers words in sequence, and if the last may go on, for less also with longer ones there.
pub(crate) fn offer_phrase(term: &mut Term, words: &[PhraseWord], credit: Share) {
    let is_open = words
        .last()
        .is_some_and(|last| last.pattern.end == WordEnd::Open);
    let mut whole = words.to_vec();
    if let Some(last) = whole.last_mut() {
        last.pattern.end = WordEnd::Whole;
    }
    term.offer(Alternative {
        form: Form::Phrase(whole),
        credit,
    });
    if is_open {
        term.offer(Alternative {
            form: Form::Phrase(words.to_vec()),
            credit: credit.times(PREFIX),
        });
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

/// Leaves out some of too many terms: the optional ones first, then the most common, and of equal ones
/// the last. The others stay in order.
fn keep_rarest(terms: &mut Vec<Term>) {
    let of = |(at, term): (usize, &Term)| (term.need == Need::Optional, term.pages, at);
    let all: Vec<(bool, u32, usize)> = terms.iter().enumerate().map(of).collect();
    let mut terms_left = all.iter();
    terms.retain(|_| {
        let place = |term| all.iter().filter(|other| *other < term).count();
        terms_left.next().is_some_and(|term| place(term) < TERMS)
    });
}

#[cfg(test)]
#[path = "understand_tests.rs"]
mod tests;
