//! The first letters of the words of a title: "SLA" is a "Service level agreement".

use std::ops::Range;

use super::query::is_filler;
use super::runs::is_unspaced;

/// How many words are shortened to their first letters. Two letters stand for too much, and more than six for nothing.
pub const INITIALS: std::ops::RangeInclusive<usize> = 3..=6;

fn letter(word: &str) -> Option<char> {
    let first = word.chars().next().filter(|c| c.is_alphabetic());
    first.filter(|_| !is_unspaced(word))
}

/// The first letters of all words of a title, and of those that say something. Every abbreviation that [`initials`] finds
/// is a part of it: whoever keeps it looks through very many titles for one of them in no time.
#[must_use]
pub fn first_letters(words: &[&str]) -> String {
    let mut letters = String::new();
    for has_filler in [true, false] {
        for word in words {
            if has_filler || !is_filler(word) {
                letters.push(letter(word).unwrap_or(' '));
            }
        }
        letters.push(' ');
    }
    letters
}

/// Every abbreviation of words that stand side by side in a title, with those words. Common words such as "of" can be left
/// out: a "State of the art" is a "sota" and an "sa", of which the second is too short.
#[must_use]
pub fn initials(words: &[&str]) -> Vec<(String, Range<usize>)> {
    let letters: Vec<Option<char>> = words.iter().map(|word| letter(word)).collect();
    let telling: Vec<(usize, Option<char>)> = letters.iter().copied().enumerate().collect();
    let content = telling.iter().copied().zip(words);
    let content: Vec<_> = content
        .filter_map(|(letter, word)| (!is_filler(word)).then_some(letter))
        .collect();
    let mut found: Vec<(String, Range<usize>)> = Vec::new();
    let ways = if content.len() == telling.len() {
        vec![telling]
    } else {
        vec![telling, content]
    };
    for letters in ways {
        for run in INITIALS.flat_map(|length| letters.windows(length)) {
            let text: Option<String> = run.iter().map(|(_, letter)| *letter).collect();
            if let (Some(text), [(first, _), .., (last, _)]) = (text, run) {
                found.push((text, *first..last + 1));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn every_abbreviation_is_a_part_of_the_first_letters(
            words in prop::collection::vec("the|of|a|[a-d]{1,3}|[0-9]|東京", 0..9),
        ) {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let letters = first_letters(&words);
            for (text, _) in initials(&words) {
                prop_assert!(letters.contains(&text), "{text:?} in {letters:?}");
            }
        }
    }

    #[test]
    fn a_title_has_the_first_letters_of_its_words() {
        let of = |title: &str| -> Vec<String> {
            let words: Vec<&str> = title.split(' ').collect();
            initials(&words).into_iter().map(|(text, _)| text).collect()
        };
        assert_eq!(of("mean time between failures"), ["mtb", "tbf", "mtbf"]);
        assert_eq!(of("state of the art"), ["sot", "ota", "sota"]);
        assert_eq!(of("standard of good care"), ["sog", "ogc", "sogc", "sgc"]);
        assert_eq!(of("plan b"), [""; 0]);
        assert_eq!(of("team meeting 2026 june"), [""; 0]);
    }

    #[test]
    fn the_words_are_known() {
        let words = ["the", "service", "level", "agreement"];
        let found = initials(&words);
        assert!(found.contains(&("sla".to_owned(), 1..4)), "{found:?}");
    }
}
