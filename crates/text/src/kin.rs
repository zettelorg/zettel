//! What is left of a word without the endings that languages in Latin letters give it.
//!
//! The stemmer of a word is chosen by its script, so every word in Latin letters gets the English one. German, French and
//! Spanish form plurals otherwise: `Häuser`, `chevaux`, `canciones`. This takes off their commonest endings, all by one
//! rule for all of them, because nobody knows the language of a page, let alone that of one word. Two words of which the
//! same is left are akin: mostly forms of one word, and now and then two words of another language.

/// The fewest letters that are left.
const LEFT: usize = 4;

/// Longer ones first: of those that a word ends with the first that leaves enough of it is taken off. Folded, so without
/// accents.
const ENDINGS: [&str; 8] = ["ern", "em", "en", "er", "es", "e", "s", "x"];

/// What is left of a folded word without its ending. `None` for a word that is too short, or not all in Latin letters.
#[must_use]
pub fn kin(word: &str) -> Option<String> {
    let is_latin = word.bytes().all(|byte| byte.is_ascii_lowercase());
    if !is_latin || word.len() < LEFT {
        return None;
    }
    // `cheval` and `chevaux`, `journal` and `journaux`.
    if let Some(rest) = word
        .strip_suffix("aux")
        .filter(|rest| rest.len() + 2 >= LEFT)
    {
        return Some(format!("{rest}al"));
    }
    let left = |ending: &&str| word.strip_suffix(*ending).filter(|left| left.len() >= LEFT);
    let left = ENDINGS.iter().find_map(left).unwrap_or(word);
    Some(left.to_owned())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn forms_of_a_word_are_akin() {
        for (one, other) in [
            ("haus", "hauser"),
            ("buch", "bucher"),
            ("rechnung", "rechnungen"),
            ("bild", "bildern"),
            ("cheval", "chevaux"),
            ("journal", "journaux"),
            ("maison", "maisons"),
            ("cancion", "canciones"),
            ("libro", "libros"),
            ("casa", "casas"),
        ] {
            assert_eq!(kin(one), kin(other), "{one} {other}");
        }
    }

    #[test]
    fn short_words_codes_and_other_scripts_have_no_kin() {
        for word in ["tea", "x86", "abc123s", "книга", "東京", ""] {
            assert_eq!(kin(word), None, "{word}");
        }
        for (one, other) in [("tea", "team"), ("later", "late"), ("expresso", "express")] {
            assert!(
                kin(one).is_none() || kin(one) != kin(other),
                "{one} {other}"
            );
        }
    }

    proptest! {
        /// Whoever looks for words with the kin of another can look at how they begin.
        #[test]
        fn only_the_end_of_a_word_is_taken(word in "[a-z]{0,12}") {
            if let Some(kin) = kin(&word) {
                let same = word.bytes().zip(kin.bytes()).take_while(|(a, b)| a == b).count();
                prop_assert!(same >= LEFT - 1 && kin.len() <= word.len());
            }
        }
    }
}
