//! Compounds taken apart: "postgres-upgrade" is also `postgres` and `upgrade`, in any place.

use zettel_text::{Pattern, PhraseWord, QueryTerm, Quoting, WordEnd};

use crate::constants::JOINED;
use crate::quality::is_number;
use crate::terms::{Alternative, Form, Term};

/// The terms that a compound is made of. `None` if it is none, or if it is a number such as a date or
/// an address, whose parts mean nothing apart.
pub(crate) fn parts(typed: &QueryTerm) -> Option<Vec<QueryTerm>> {
    let is_compound = typed.quoting == Quoting::Plain && typed.joined.is_some();
    if !is_compound {
        return None;
    }
    let belongs_together = |a: &PhraseWord, b: &PhraseWord| {
        a.pattern.text.ends_with(|c: char| c.is_ascii_digit()) && is_number(&b.pattern.text)
    };
    let parts: Vec<_> = typed.words.chunk_by(belongs_together).collect();
    if parts.len() < 2 {
        return None;
    }
    Some(parts.into_iter().map(|part| term(typed, part)).collect())
}

fn term(typed: &QueryTerm, part: &[PhraseWord]) -> QueryTerm {
    let texts: Vec<&str> = part.iter().map(|word| word.pattern.text.as_str()).collect();
    let end = part.last().map_or(WordEnd::Whole, |word| word.pattern.end);
    let words = part.iter().enumerate().map(|(offset, word)| PhraseWord {
        offset,
        pattern: word.pattern.clone(),
    });
    QueryTerm {
        words: words.collect(),
        joined: (texts.len() > 1).then(|| Pattern {
            text: texts.join("."),
            end,
        }),
        ..typed.clone()
    }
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
    let form = Form::Phrase(vec![
        word(0, first, WordEnd::Whole),
        word(1, second, typed.end),
    ]);
    term.offer(Alternative {
        form,
        credit: JOINED,
    });
}
