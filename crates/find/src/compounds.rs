//! Compounds taken apart: "postgres-upgrade" is also `postgres` and `upgrade`, in any place.

use zettel_text::{Pattern, PhraseWord, QueryTerm, Quoting, WordEnd, is_unspaced};

use crate::constants::JOINED;
use crate::quality::is_number;
use crate::terms::Term;
use crate::understand::offer_phrase;

/// The terms that a compound is made of, and equally words with a slash or another sign between them.
/// `None` if there is only one, or if it is a number such as a date or an address, or text without
/// spaces, whose parts mean nothing apart.
pub(crate) fn parts(typed: &QueryTerm) -> Option<Vec<QueryTerm>> {
    if typed.quoting == Quoting::Quoted {
        return None;
    }
    let parts: Vec<_> = typed.words.chunk_by(belongs_together).collect();
    if parts.len() < 2 {
        return None;
    }
    let parts = parts.into_iter().filter_map(|part| term(typed, part));
    Some(parts.collect())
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
    offer_phrase(term, &words, JOINED);
}
