//! Compounds taken apart: "postgres-upgrade" is also `postgres` and `upgrade`, in any place.

use zettel_text::{Pattern, PhraseWord, QueryTerm, Quoting, WordEnd, is_unspaced};

use crate::joined::joined_as_one;
use crate::quality::is_number;
use crate::terms::Term;
use crate::understand::offer_phrase;
use crate::unspaced;

/// The terms that a compound is made of, and equally words with a slash or another sign between them, and a text without
/// spaces that has several words. `None` if there is only one, or if it is a number such as a date or an address.
pub(crate) fn parts(typed: &QueryTerm) -> Option<Vec<QueryTerm>> {
    if typed.quoting == Quoting::Quoted {
        return None;
    }
    let runs = typed.words.chunk_by(belongs_together);
    let parts = runs.flat_map(|part| match unspaced::words(part) {
        Some(words) => words.into_iter().map(|words| plain(typed, words)).collect(),
        None => Vec::from_iter(term(typed, part)),
    });
    let parts: Vec<QueryTerm> = parts.collect();
    (parts.len() > 1 || is_shorter(&parts, typed)).then_some(parts)
}

/// Whether only one part is left of a text, because the rest are particles.
fn is_shorter(parts: &[QueryTerm], typed: &QueryTerm) -> bool {
    let words = |term: &QueryTerm| term.words.len();
    parts.first().is_some_and(|part| words(part) < words(typed))
}

fn plain(typed: &QueryTerm, words: Vec<PhraseWord>) -> QueryTerm {
    QueryTerm {
        words,
        joined: None,
        ..typed.clone()
    }
}

fn belongs_together(a: &PhraseWord, b: &PhraseWord) -> bool {
    // The last character of a text without spaces is no word of its own and leaves a gap.
    let is_next = b.offset == a.offset + 1;
    let [a, b] = [a, b].map(|word| word.pattern.text.as_str());
    let ends_with_digit = a.ends_with(|c: char| c.is_ascii_digit());
    match (is_unspaced(a), is_unspaced(b)) {
        (true, true) => is_next,
        (false, true) => ends_with_digit,
        (true, false) => is_number(b),
        (false, false) => ends_with_digit && is_number(b),
    }
}

fn term(typed: &QueryTerm, part: &[PhraseWord]) -> Option<QueryTerm> {
    let (first, last) = (part.first()?, part.last()?);
    let texts: Vec<&str> = part.iter().map(|word| word.pattern.text.as_str()).collect();
    let is_compound = typed.joined.is_some() && part.len() > 1;
    let words = part.iter().map(|word| PhraseWord {
        offset: word.offset - first.offset,
        pattern: word.pattern.clone(),
    });
    Some(QueryTerm {
        words: words.collect(),
        joined: is_compound.then(|| Pattern {
            text: texts.join("."),
            end: last.pattern.end,
        }),
        ..typed.clone()
    })
}

/// Lets a word of letters and digits also mean the two apart: `vlan20` is "VLAN 20".
pub(crate) fn add(term: &mut Term) {
    let Some(typed) = &term.typed else {
        return;
    };
    let is_digit = |c: char| c.is_ascii_digit();
    let starts_with_digit = typed.text.starts_with(is_digit);
    let Some(at) = typed.text.find(|c: char| is_digit(c) != starts_with_digit) else {
        return;
    };
    let (first, second) = typed.text.split_at(at);
    if second.contains(|c: char| is_digit(c) == starts_with_digit) {
        return;
    }
    let word = |offset, text: &str, end| PhraseWord {
        offset,
        pattern: Pattern {
            text: text.to_owned(),
            end,
        },
    };
    let words = [word(0, first, WordEnd::Whole), word(1, second, typed.end)];
    offer_phrase(term, &words, joined_as_one());
}
