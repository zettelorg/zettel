//! How well a word of a title answers a typed word.

use zettel_text::{WordEnd, stem};

use crate::constants::{
    INSIDE, NUMBER_PREFIX, OTHER_FORM, OTHER_LETTERS, PREFIX, SAME_LETTERS, SHORTEST_PART, STARTS,
    TYPED_SHARE,
};
use crate::share::Share;

/// What counts as another form of a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Likeness {
    /// Two words that begin alike. That is a guess, for languages without a stemmer: "kündigen" and
    /// "Kündigung", but also "host" and "hostel".
    Guessed,
    /// Two words with one stem.
    Certain,
}

/// How well `word`, of a title, answers `typed`. `None` if it does not. Both are folded.
///
/// This is the only place that decides it. Only the word itself gets [`Share::ALL`].
#[must_use]
pub fn quality(typed: &str, word: &str, end: WordEnd, likeness: Likeness) -> Option<Share> {
    if typed == word {
        return Some(Share::ALL);
    }
    if typed.is_empty() {
        return None;
    }
    if word.starts_with(typed)
        && let Some(share) = beginning(typed, end)
    {
        return Some(with_typed(share, typed, word));
    }
    if is_other_form(typed, word, likeness) {
        return Some(OTHER_FORM);
    }
    let is_inside = !is_number(typed) && is_long_enough(typed) && word.contains(typed);
    is_inside.then(|| with_typed(INSIDE, typed, word))
}

/// Whether `text` is digits and nothing else.
pub(crate) fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// What the beginning of a word is worth, if it counts.
fn beginning(typed: &str, end: WordEnd) -> Option<Share> {
    match end {
        WordEnd::Open if is_number(typed) => Some(NUMBER_PREFIX),
        WordEnd::Open => Some(PREFIX),
        WordEnd::Whole if !is_long_enough(typed) => None,
        WordEnd::Whole if is_number(typed) => Some(NUMBER_PREFIX),
        WordEnd::Whole => Some(STARTS),
    }
}

pub(crate) fn is_long_enough(typed: &str) -> bool {
    typed.chars().nth(SHORTEST_PART - 1).is_some()
}

fn with_typed(share: Share, typed: &str, word: &str) -> Share {
    let typed = Share::of(typed.chars().count(), word.chars().count());
    Share::new(share.get() + TYPED_SHARE * typed.get())
}

/// Whether two words are forms of one: `watering` and `waters`.
fn is_other_form(typed: &str, word: &str, likeness: Likeness) -> bool {
    if is_number(typed) {
        return false;
    }
    let pairs = typed.chars().zip(word.chars());
    let same = pairs.take_while(|(a, b)| a == b).count();
    // Finding a stem takes longer than this look, which rules out almost every word.
    if same < SHORTEST_PART {
        return false;
    }
    let is_guess = match likeness {
        Likeness::Guessed => begins_alike(typed, word, same),
        Likeness::Certain => false,
    };
    is_guess || stem(typed).is_some_and(|own| stem(word) == Some(own))
}

/// Whether two words that begin with so many same letters end in few others.
fn begins_alike(typed: &str, word: &str, same: usize) -> bool {
    let [typed, word] = [typed, word].map(|text| text.chars().count());
    same >= SAME_LETTERS
        && same * 3 >= typed * 2
        && typed - same <= OTHER_LETTERS
        && word - same <= OTHER_LETTERS
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn percent(typed: &str, word: &str, end: WordEnd) -> Option<f64> {
        quality(typed, word, end, Likeness::Guessed)
            .map(|share| (share.get() * 1_000.0).round() / 10.0)
    }

    #[test]
    fn each_way_to_answer_has_its_worth() {
        for (typed, word, end, expected) in [
            // The word itself.
            ("road", "road", WordEnd::Whole, Some(100.0)),
            ("5", "5", WordEnd::Open, Some(100.0)),
            // The beginning of a word being typed, from the first letter on.
            ("road", "roadside", WordEnd::Open, Some(90.0)),
            ("r", "road", WordEnd::Open, Some(87.5)),
            ("доро", "дорожная", WordEnd::Open, Some(90.0)),
            ("東", "東京", WordEnd::Open, Some(90.0)),
            // The beginning of another word, from three letters on.
            ("road", "roadside", WordEnd::Whole, Some(80.0)),
            ("ro", "road", WordEnd::Whole, None),
            // Digits.
            ("20", "2026", WordEnd::Open, Some(30.0)),
            ("202", "2026", WordEnd::Whole, Some(32.5)),
            ("26", "2026", WordEnd::Open, None),
            ("026", "2026", WordEnd::Open, None),
            ("2025", "2026", WordEnd::Open, None),
            // Another form.
            ("restoring", "restore", WordEnd::Whole, Some(80.0)),
            ("restore", "restoring", WordEnd::Open, Some(80.0)),
            ("planted", "planets", WordEnd::Whole, None),
            ("contact", "contradiction", WordEnd::Whole, None),
            // Inside a word, from three characters on.
            ("keeping", "housekeeping", WordEnd::Whole, Some(50.8)),
            ("ee", "housekeeping", WordEnd::Open, None),
            ("road", "", WordEnd::Open, None),
            ("", "road", WordEnd::Open, None),
        ] {
            assert_eq!(
                percent(typed, word, end),
                expected,
                "{typed} {word} {end:?}"
            );
        }
    }

    #[test]
    fn only_a_stem_makes_sure_that_two_words_are_forms_of_one() {
        for (typed, word, is_certain) in [
            ("restoring", "restore", true),
            ("hostel", "host", false),
            ("kundigung", "kundigen", false),
            ("host", "hostel", true),
            ("platzchen", "weihnachtsplatzchen", true),
        ] {
            let of = |likeness| quality(typed, word, WordEnd::Whole, likeness);
            assert!(of(Likeness::Guessed).is_some(), "{typed} {word}");
            assert_eq!(
                of(Likeness::Certain).is_some(),
                is_certain,
                "{typed} {word}"
            );
        }
    }

    fn end() -> impl Strategy<Value = WordEnd> {
        prop_oneof![Just(WordEnd::Whole), Just(WordEnd::Open)]
    }

    proptest! {
        #[test]
        fn nothing_is_as_good_as_the_word_itself(
            typed in "[a-c0-1]{0,6}|[а-в東京]{0,4}",
            rest in "[a-c0-1]{0,6}|[а-в東京]{0,4}",
            before in "[a-c]{0,3}",
            end in end(),
        ) {
            prop_assert_eq!(quality(&typed, &typed, end, Likeness::Certain), Some(Share::ALL));
            for word in [format!("{typed}{rest}"), format!("{before}{typed}{rest}"), rest] {
                let share = quality(&typed, &word, end, Likeness::Guessed).unwrap_or_default();
                prop_assert!(share == Share::ALL && word == typed || share < Share::ALL);
            }
        }
    }
}
