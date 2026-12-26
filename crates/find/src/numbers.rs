//! Numbers with and without separators: `18000` and `18,000` are one.

use zettel_text::{QueryTerm, Quoting, WordEnd};

use crate::constants::JOINED;
use crate::quality::is_number;
use crate::share::Share;
use crate::terms::{Alternative, Term};

/// The digits between two separators.
const GROUP: usize = 3;

/// Lets a number also mean its other spelling.
pub(crate) fn add(term: &mut Term, typed: &QueryTerm) {
    if typed.quoting == Quoting::Quoted {
        return;
    }
    let digits: Vec<&str> = typed
        .words
        .iter()
        .map(|w| w.pattern.text.as_str())
        .collect();
    if !digits.iter().all(|digits| is_number(digits)) {
        return;
    }
    match digits.as_slice() {
        [number] if number.len() > GROUP => term.offer(in_groups(number, JOINED)),
        [first, rest @ ..]
            if !rest.is_empty()
                && first.len() <= GROUP
                && rest.iter().all(|group| group.len() == GROUP) =>
        {
            term.offer(Alternative::word(digits.concat(), WordEnd::Whole, JOINED));
        }
        _ => {}
    }
}

fn in_groups(number: &str, credit: Share) -> Alternative {
    let (first, rest) = number.split_at((number.len() - 1) % GROUP + 1);
    let rest = (0..rest.len()).step_by(GROUP);
    let groups = rest.filter_map(|at| number.get(first.len() + at..first.len() + at + GROUP));
    let groups: Vec<&str> = std::iter::once(first).chain(groups).collect();
    Alternative::phrase(&groups, credit)
}
