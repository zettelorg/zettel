//! Case, accent and compatibility folding, for finding words: in search, in the names of tags and in the titles
//! that the browser matches.
//!
//! What a filter of a database compares and sorts is folded by Postgres, by the function `folded` of the
//! migrations, because the filter runs there. The two rules differ, so nothing that one of them folded is
//! compared with something that the other folded: a test of `zettel-db` reads its sources for that.

use super::symbol::is_emoji;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Marks word boundaries in scripts without spaces. It is invisible and people never type it, so
/// between such characters it is ignored.
pub(super) const ZERO_WIDTH_SPACE: char = '\u{200B}';

/// Folds a run of word characters. The result contains only letters, digits, marks and emoji, and is
/// empty if nothing of the input survives. Folding twice changes nothing.
pub(super) fn fold(raw: &str) -> String {
    if raw.is_ascii() {
        return raw.chars().filter_map(fold_basic_letter).collect();
    }
    if let Some(folded) = raw.chars().map(fold_basic_letter).collect() {
        return folded;
    }
    let mut out = String::with_capacity(raw.len());
    for c in raw.nfkc().flat_map(char::to_lowercase) {
        if has_removable_accents(c) {
            decompose_canonical(c, |part| push_folded(part, &mut out));
        } else {
            push_folded(c, &mut out);
        }
    }
    // Dropping a mark can leave neighbours that compose.
    out.nfc().collect()
}

/// Folds letters that need no normalization, as long as no mark follows them. This is only a
/// shortcut, for the most common letters outside ASCII.
fn fold_basic_letter(c: char) -> Option<char> {
    match c {
        '0'..='9' | 'a'..='z' | 'а'..='я' => Some(c),
        'A'..='Z' => Some(c.to_ascii_lowercase()),
        'А'..='Я' => char::from_u32(u32::from(c) + 0x20),
        'ё' | 'Ё' => Some('е'),
        _ => None,
    }
}

/// Whether `c` continues a word without being a letter or digit: combining marks, and invisible
/// characters such as the soft hyphen and the zero-width joiners.
pub(super) fn extends_word(c: char) -> bool {
    is_invisible(c) || is_combining_mark(c)
}

/// The character `text` consists of, if it is a single one.
pub(super) fn only_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

pub(super) fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{02BC}' | '\u{FF07}')
}

fn push_folded(c: char, out: &mut String) {
    if is_accent(c) {
        return;
    }
    if let Some(replacement) = replacement(c) {
        out.push_str(replacement);
    } else if c.is_alphanumeric() || is_emoji(c) || (is_combining_mark(c) && !is_invisible(c)) {
        out.push(c);
    }
}

/// Precomposed Latin and Greek letters, whose marks are accents.
fn has_removable_accents(c: char) -> bool {
    matches!(c,
        '\u{00C0}'..='\u{024F}' | '\u{0370}'..='\u{03FF}' | '\u{1E00}'..='\u{1FFF}')
}

/// Marks that are dropped: accents, stress marks, Hebrew points and Arabic vowel signs. Marks
/// outside these blocks are part of the letter (Indic and Thai vowel signs, kana voicing).
fn is_accent(c: char) -> bool {
    is_combining_mark(c)
        && matches!(c,
            '\u{0300}'..='\u{06FF}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// Whether something in `text` is written with an accent that nobody has to type to find it: a letter that is another one
/// with a mark, whether the two are written as one or one after the other. `ß`, `ø` and `æ` are letters of their own, and
/// so is `й`.
pub(super) fn has_accent(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    text.nfc().any(|c| {
        let mut has_mark = false;
        decompose_canonical(c, |part| has_mark |= is_accent(part));
        has_mark
            && !fold(c.encode_utf8(&mut [0; 4]))
                .chars()
                .eq(c.to_lowercase())
    })
}

fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}'
        | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Letters that decomposition does not reduce to their base letter.
fn replacement(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'þ' => "th",
        'ø' => "o",
        'đ' | 'ð' => "d",
        'ł' => "l",
        'ħ' => "h",
        'ŧ' => "t",
        'ı' => "i",
        'ς' => "σ",
        'ё' | 'ѐ' => "е",
        'ѝ' => "и",
        // Arabic: alef with hamza, madda or wasla, and final yeh written without dots.
        'أ' | 'إ' | 'آ' | 'ٱ' => "ا",
        'ى' => "ي",
        // The Arabic stretching stroke, and modifier letters used as apostrophes.
        'ـ' | '\u{02B9}'..='\u{02BF}' => "",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accent_is_a_mark_on_a_letter() {
        for with in [
            "Résumé",
            "Re\u{301}sume\u{301}",
            "Größe",
            "ŻÓŁW",
            "Ελλάδα",
            "ёлка",
            "ǿ",
        ] {
            assert!(has_accent(with), "{with}");
        }
        for without in [
            "Resume",
            "Straße",
            "Smørrebrød",
            "æther",
            "кий",
            "ки\u{438}\u{306}",
            "東京",
            "ガ",
            "한글",
            "\u{201C}it\u{201D}",
            "☕",
        ] {
            assert!(!has_accent(without), "{without}");
        }
    }

    #[test]
    fn folds_case_and_accents() {
        for (raw, folded) in [
            ("Café", "cafe"),
            ("CAFE\u{301}", "cafe"),
            ("Straße", "strasse"),
            ("STRASSE", "strasse"),
            ("Ærøskøbing", "aeroskobing"),
            ("İstanbul", "istanbul"),
            ("ısı", "isi"),
            ("Łódź", "lodz"),
            ("Việt", "viet"),
            ("ﬁle", "file"),
            ("Ｆｕｌｌ１", "full1"),
            ("Hawaiʻi", "hawaii"),
            ("co\u{AD}operate", "cooperate"),
        ] {
            assert_eq!(fold(raw), folded, "{raw}");
        }
    }

    #[test]
    fn folds_other_scripts() {
        for (raw, folded) in [
            ("ΌΔΟΣ", "οδοσ"),
            ("όδος", "οδοσ"),
            ("Ёлка", "елка"),
            ("за\u{301}мок", "замок"),
            ("Йод", "йод"),
            ("Їжак", "їжак"),
            ("שָׁלוֹם", "שלום"),
            ("مُحَمَّد", "محمد"),
            ("أحمد", "احمد"),
            ("हिन्दी", "हिन्दी"),
            ("ｶﾞｷﾞ", "ガギ"),
            ("\u{1112}\u{1161}\u{11AB}", "한"),
        ] {
            assert_eq!(fold(raw), folded, "{raw}");
        }
    }

    #[test]
    fn the_shortcut_for_basic_letters_changes_nothing() {
        for c in '\0'..='\u{FFFF}' {
            if let Some(basic) = fold_basic_letter(c) {
                // The invisible hyphen is dropped, but keeps the text off the shortcut.
                assert_eq!(fold(&format!("{c}\u{AD}")), basic.to_string());
            }
        }
    }

    #[test]
    fn every_character_folds_to_a_fixed_point_of_word_characters() {
        for c in '\0'..=char::MAX {
            let once = fold(&c.to_string());
            assert_eq!(fold(&once), once, "{c:?}");
            assert!(
                once.chars()
                    .all(|c| c.is_alphanumeric() || is_combining_mark(c) || is_emoji(c)),
                "{c:?} -> {once:?}"
            );
        }
    }
}
