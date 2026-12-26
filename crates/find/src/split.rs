//! One typed word that is two: "holzhaus" is `holz` and `haus`.

use zettel_text::{Pattern, WordEnd};

use crate::constants::{JOINED, SPLIT};
use crate::quality::is_number;
use crate::terms::{Alternative, Form};
use crate::vocabulary::Vocabulary;

/// The fewest letters of a word that is split.
const SHORTEST: usize = 6;
/// The fewest letters of each part, and the fewest digits.
const PART: usize = 3;
const NUMBER_PART: usize = 2;

/// The two known words that `word` is made of. Of several ways to cut it, the one whose rarer part
/// is most common.
pub(crate) fn split(word: &str, words: &dyn Vocabulary) -> Option<Alternative> {
    let cuts: Vec<usize> = word.char_indices().map(|(at, _)| at).collect();
    if cuts.len() < SHORTEST {
        return None;
    }
    let is_number = is_number(word);
    let least = if is_number { NUMBER_PART } else { PART };
    let count = |part: &str| words.count(part, WordEnd::Whole);
    let mut best: Option<(u32, (&str, &str))> = None;
    for at in cuts.get(least..=cuts.len() - least)? {
        let (first, second) = word.split_at(*at);
        let pages = count(first).min(count(second));
        if pages > best.map_or(0, |(pages, _)| pages) {
            best = Some((pages, (first, second)));
        }
    }
    let (_, (first, second)) = best?;
    Some(if is_number {
        // Digits apart from each other are other numbers.
        Alternative::phrase(&[first, second], JOINED)
    } else {
        let parts = [first, second].map(|part| Pattern {
            text: part.to_owned(),
            end: WordEnd::Open,
        });
        Alternative {
            form: Form::All(parts.to_vec()),
            credit: SPLIT,
        }
    })
}
