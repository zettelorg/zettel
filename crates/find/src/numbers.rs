//! Numbers with and without separators, and versions with and without a `v`: `18000` and `18,000` are
//! one, and so are `v2.4.1` and `2.4.1`.

use zettel_text::{Pattern, QueryTerm, Quoting, WordEnd};

use crate::constants::START;
use crate::joined::joined_as_one;
use crate::quality::is_number;
use crate::terms::{Alternative, Term};
use crate::understand::{offer_phrase, offer_word};

/// The digits between two separators. A fact, not a choice.
const GROUP: usize = 3;

/// Lets a number also mean its other spellings.
pub(crate) fn add(term: &mut Term, typed: &QueryTerm) {
    if typed.quoting == Quoting::Quoted {
        return;
    }
    let texts = typed.words.iter().map(|word| word.pattern.text.as_str());
    let mut digits: Vec<&str> = texts.collect();
    let version = digits.first_mut().and_then(|first| {
        *first = first.strip_prefix('v')?;
        Some(())
    });
    if !digits.iter().all(|digits| is_number(digits)) {
        return;
    }
    if version.is_some() {
        without_v(term, typed, digits.first().copied().unwrap_or_default());
        return;
    }
    if let Some(joined) = &typed.joined {
        // Version 2.4.1 is often written v2.4.1.
        let version = Pattern {
            text: format!("v{}", joined.text),
            end: joined.end,
        };
        offer_word(term, &version, joined_as_one(), START);
    }
    match digits.as_slice() {
        [number] if number.len() > GROUP => term.offer(in_groups(number)),
        [first, rest @ ..]
            if !rest.is_empty()
                && first.len() <= GROUP
                && rest.iter().all(|group| group.len() == GROUP) =>
        {
            term.offer(Alternative::word(
                digits.concat(),
                WordEnd::Whole,
                joined_as_one(),
            ));
        }
        _ => {}
    }
}

/// Lets `v2.4.1` also mean 2.4.1. One number alone means too little for that.
fn without_v(term: &mut Term, typed: &QueryTerm, first: &str) {
    if typed.words.len() < 2 {
        return;
    }
    let mut words = typed.words.clone();
    if let Some(word) = words.first_mut() {
        first.clone_into(&mut word.pattern.text);
    }
    offer_phrase(term, &words, joined_as_one());
}

fn in_groups(number: &str) -> Alternative {
    let (first, rest) = number.split_at((number.len() - 1) % GROUP + 1);
    let rest = (0..rest.len()).step_by(GROUP);
    let groups = rest.filter_map(|at| number.get(first.len() + at..first.len() + at + GROUP));
    let groups: Vec<&str> = std::iter::once(first).chain(groups).collect();
    Alternative::phrase(&groups, joined_as_one())
}
