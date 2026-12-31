//! How well a word of a title answers a typed word.

use zettel_text::{WordEnd, inflected, kin, stem};

use crate::constants::{NUMBER_START, OTHER_LETTERS, SAME_LETTERS, SHORTEST_PART, START};
use crate::evidence::{Evidence, Proof};
use crate::share::Share;

/// What counts as another form of a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Likeness {
    /// Two words that begin alike as well. That is a guess, for languages without a stemmer: "kündigen" and
    /// "Kündigung", but also "host" and "hostel".
    Guessed,
    /// Two words with one stem, or that differ by an ending.
    Certain,
}

/// How well `word`, of a title, answers `typed`. `None` if it does not. Both are folded.
///
/// This is the only place that decides it. Only the word itself is a [`Proof::FULL`].
#[must_use]
pub fn quality(typed: &str, word: &str, end: WordEnd, likeness: Likeness) -> Option<Proof> {
    if typed == word {
        return Some(Proof::FULL);
    }
    if typed.is_empty() {
        return None;
    }
    let form = other_form(typed, word, likeness);
    let begins = word
        .starts_with(typed)
        .then(|| beginning(typed, end))
        .flatten()
        .map(|least| Proof::new(Evidence::begins(end), with_typed(least, typed, word)));
    let as_form = form.map(|evidence| Proof::new(evidence, Share::ALL));
    if let Some(proof) = as_form.into_iter().chain(begins).reduce(Proof::or) {
        return Some(proof);
    }
    let is_inside = !is_number(typed) && is_long_enough(typed) && word.contains(typed);
    is_inside.then(|| Proof::new(Evidence::Inside, with_typed(START, typed, word)))
}

/// Whether `text` is digits and nothing else.
pub(crate) fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The least part of a full beginning that the beginning of a word is worth, if it counts.
fn beginning(typed: &str, end: WordEnd) -> Option<Share> {
    match end {
        WordEnd::Whole if !is_long_enough(typed) => None,
        WordEnd::Open | WordEnd::Whole if is_number(typed) => Some(NUMBER_START),
        WordEnd::Open | WordEnd::Whole => Some(START),
    }
}

pub(crate) fn is_long_enough(typed: &str) -> bool {
    typed.chars().nth(SHORTEST_PART - 1).is_some()
}

/// `least`, and of what is left as much as was typed of the longer word.
fn with_typed(least: Share, typed: &str, word: &str) -> Share {
    let typed = Share::of(typed.chars().count(), word.chars().count());
    Share::new(least.get() + (1.0 - least.get()) * typed.get())
}

/// Whether two words are forms of one: `watering` and `waters`.
fn other_form(typed: &str, word: &str, likeness: Likeness) -> Option<Evidence> {
    if is_number(typed) {
        return None;
    }
    let pairs = typed.chars().zip(word.chars());
    let same = pairs.take_while(|(a, b)| a == b).count();
    // Finding a stem takes longer than this look, which rules out almost every word.
    if same < SHORTEST_PART {
        return None;
    }
    if inflected(typed).is_some_and(|own| inflected(word) == Some(own)) {
        return Some(Evidence::Form);
    }
    let is_one =
        |of: fn(&str) -> Option<String>| of(typed).is_some_and(|own| of(word) == Some(own));
    if is_one(stem) || is_one(kin) {
        return Some(Evidence::Alike);
    }
    let is_alike = match likeness {
        Likeness::Guessed => begins_alike(typed, word, same),
        Likeness::Certain => false,
    };
    is_alike.then_some(Evidence::Similar)
}

/// Whether a word has this stem, or is this without its ending.
pub(crate) fn is_akin(word: &str, wanted: &str) -> bool {
    [stem(word), kin(word)]
        .iter()
        .flatten()
        .any(|root| root == wanted)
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

    fn answer(typed: &str, word: &str, end: WordEnd) -> Option<Evidence> {
        quality(typed, word, end, Likeness::Guessed).map(Proof::evidence)
    }

    #[test]
    fn each_way_to_answer_has_its_kind() {
        use Evidence::{Alike, Beginning, Begun, Form, Inside, Whole};
        for (typed, word, end, expected) in [
            // The word itself.
            ("road", "road", WordEnd::Whole, Some(Whole)),
            ("5", "5", WordEnd::Open, Some(Whole)),
            // The beginning of a word being typed, from the first letter on.
            ("road", "roadside", WordEnd::Open, Some(Begun)),
            ("r", "road", WordEnd::Open, Some(Begun)),
            ("доро", "дорожная", WordEnd::Open, Some(Begun)),
            ("東", "東京", WordEnd::Open, Some(Begun)),
            // The beginning of another word, from three letters on.
            ("road", "roadside", WordEnd::Whole, Some(Beginning)),
            ("ro", "road", WordEnd::Whole, None),
            // Digits.
            ("20", "2026", WordEnd::Open, Some(Begun)),
            ("202", "2026", WordEnd::Whole, Some(Beginning)),
            ("26", "2026", WordEnd::Open, None),
            ("026", "2026", WordEnd::Open, None),
            ("2025", "2026", WordEnd::Open, None),
            // Its stem is that of the longer word, and it is the beginning of it as well.
            ("vacat", "vacation", WordEnd::Open, Some(Begun)),
            ("vacat", "vacation", WordEnd::Whole, Some(Alike)),
            // Another form, also of a word that it begins.
            ("restoring", "restore", WordEnd::Whole, Some(Form)),
            ("restore", "restoring", WordEnd::Open, Some(Form)),
            ("plant", "plants", WordEnd::Whole, Some(Form)),
            ("rechnung", "rechnungen", WordEnd::Whole, Some(Alike)),
            ("limitation", "limiting", WordEnd::Whole, Some(Alike)),
            ("cheval", "chevaux", WordEnd::Whole, Some(Alike)),
            ("planted", "planets", WordEnd::Whole, None),
            ("contact", "contradiction", WordEnd::Whole, None),
            // Inside a word, from three characters on.
            ("keeping", "housekeeping", WordEnd::Whole, Some(Inside)),
            ("ee", "housekeeping", WordEnd::Open, None),
            ("road", "", WordEnd::Open, None),
            ("", "road", WordEnd::Open, None),
        ] {
            assert_eq!(answer(typed, word, end), expected, "{typed} {word} {end:?}");
        }
    }

    #[test]
    fn only_a_stem_makes_sure_that_two_words_are_forms_of_one() {
        for (typed, word, is_certain) in [
            ("restoring", "restore", true),
            ("hostel", "host", false),
            ("kundigung", "kundigen", false),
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
            prop_assert_eq!(quality(&typed, &typed, end, Likeness::Certain), Some(Proof::FULL));
            for word in [format!("{typed}{rest}"), format!("{before}{typed}{rest}"), rest] {
                let proof = quality(&typed, &word, end, Likeness::Guessed);
                let is_less = proof.is_none_or(|proof| {
                    proof.evidence() > Evidence::Whole && proof.share() < Share::ALL
                });
                prop_assert!(is_less || word == typed);
            }
        }

        /// A piece of a word is sure of nothing, but for the beginning of one that is being typed.
        #[test]
        fn a_piece_of_a_longer_word_is_a_guess(
            typed in "[a-z]{3,8}",
            before in "[a-z]{0,4}",
            after in "[a-z]{1,4}",
        ) {
            let word = format!("{before}{typed}{after}");
            let proof = quality(&typed, &word, WordEnd::Whole, Likeness::Certain);
            let evidence = proof.map(Proof::evidence);
            prop_assert!(evidence.is_some());
            let is_sure = evidence.is_some_and(|it| it.is_sure());
            prop_assert_eq!(is_sure, evidence == Some(Evidence::Form));
        }
    }
}
