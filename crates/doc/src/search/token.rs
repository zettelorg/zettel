//! Splitting text into positioned tokens. Each token occupies exactly one position.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::fold::{extends_word, fold, is_apostrophe};

/// Longest folded word or character that is kept, in bytes. Anything longer (encoded data, a
/// letter with hundreds of marks) is cut to this length on both the page and the query side, so
/// it is still found. Far below the 2046 bytes Postgres allows, to keep such junk cheap.
pub(super) const MAX_WORD_BYTES: usize = 255;

/// One position of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Token {
    /// The folded text: a word, or a pair of characters.
    pub(super) text: String,
    /// The bytes of the original text it came from.
    pub(super) range: Range<usize>,
    pub(super) kind: TokenKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenKind {
    /// A word of a script that puts spaces between words.
    Word,
    /// A character of a script that does not, paired with the next one. The first of the two ends
    /// at byte `first_end` of the original text.
    Pair { first_end: usize },
    /// The last character of a run of such characters, or the only one.
    Last,
}

/// The tokens of `text`, in order.
pub(super) fn tokenize(text: &str) -> impl Iterator<Item = Token> {
    Runs { text, at: 0 }.flat_map(move |run| {
        let (word, pairs) = match run.class {
            Class::Spaced => (word_token(text, run.range), Vec::new()),
            Class::Unspaced => (None, pair_tokens(text, run.range)),
        };
        word.into_iter().chain(pairs)
    })
}

fn word_token(text: &str, range: Range<usize>) -> Option<Token> {
    let folded = fold_capped(&text[range.clone()]);
    (!folded.is_empty()).then_some(Token {
        text: folded,
        range,
        kind: TokenKind::Word,
    })
}

fn pair_tokens(text: &str, range: Range<usize>) -> Vec<Token> {
    let characters: Vec<(String, Range<usize>)> = text[range.clone()]
        .grapheme_indices(true)
        .map(|(offset, raw)| {
            let start = range.start + offset;
            (fold_capped(raw), start..start + raw.len())
        })
        .filter(|(folded, _)| !folded.is_empty())
        .collect();
    let next = characters.iter().skip(1).map(Some).chain([None]);
    characters
        .iter()
        .zip(next)
        .map(|((first, range), next)| match next {
            Some((second, second_range)) => Token {
                text: format!("{first}{second}"),
                range: range.start..second_range.end,
                kind: TokenKind::Pair {
                    first_end: range.end,
                },
            },
            None => Token {
                text: first.clone(),
                range: range.clone(),
                kind: TokenKind::Last,
            },
        })
        .collect()
}

fn fold_capped(raw: &str) -> String {
    let mut folded = fold(raw);
    folded.truncate(folded.floor_char_boundary(MAX_WORD_BYTES));
    folded
}

/// A maximal stretch of word characters of one class.
struct Run {
    range: Range<usize>,
    class: Class,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Spaced,
    Unspaced,
}

impl Class {
    fn of(c: char) -> Self {
        match c {
            // Thai and Lao; Burmese; Hangul letters; Khmer.
            '\u{0E00}'..='\u{0EFF}'
            | '\u{1000}'..='\u{109F}'
            | '\u{1100}'..='\u{11FF}'
            | '\u{1780}'..='\u{17FF}'
            // Radicals, kana, Bopomofo, compatibility Hangul, ideographs.
            | '\u{2E80}'..='\u{31FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            // Hangul extended A; Burmese extended B and A; Hangul syllables and extended B.
            | '\u{A960}'..='\u{A97F}'
            | '\u{A9E0}'..='\u{A9FF}'
            | '\u{AA60}'..='\u{AA7F}'
            | '\u{AC00}'..='\u{D7FF}'
            // Compatibility ideographs; half-width kana and Hangul; supplementary kana and
            // ideographs.
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF66}'..='\u{FFDC}'
            | '\u{1AFF0}'..='\u{1B16F}'
            | '\u{20000}'..='\u{3FFFF}' => Self::Unspaced,
            _ => Self::Spaced,
        }
    }
}

struct Runs<'a> {
    text: &'a str,
    at: usize,
}

impl Iterator for Runs<'_> {
    type Item = Run;

    fn next(&mut self) -> Option<Run> {
        let start = self.at + self.text[self.at..].find(starts_word)?;
        let class = Class::of(self.text[start..].chars().next()?);
        let end = run_end(self.text, start, class);
        let (end, resume) = match class {
            Class::Spaced => split_contraction(self.text, start..end),
            Class::Unspaced => (end, end),
        };
        self.at = resume;
        Some(Run {
            range: start..end,
            class,
        })
    }
}

fn starts_word(c: char) -> bool {
    c.is_alphanumeric() && !is_apostrophe(c)
}

fn run_end(text: &str, start: usize, class: Class) -> usize {
    text[start..]
        .find(|c| !(extends_word(c) || (starts_word(c) && Class::of(c) == class)))
        .map_or(text.len(), |length| start + length)
}

/// Applies the English contraction rules to the word at `word`. Returns where the word ends and
/// where to continue reading.
fn split_contraction(text: &str, word: Range<usize>) -> (usize, usize) {
    let unchanged = (word.end, word.end);
    let Some(apostrophe) = text[word.end..]
        .chars()
        .next()
        .filter(|c| is_apostrophe(*c))
    else {
        return unchanged;
    };
    let suffix_start = word.end + apostrophe.len_utf8();
    let suffix_end = run_end(text, suffix_start, Class::Spaced);
    let is_negated = text[word.clone()].ends_with(['n', 'N']);
    match text[suffix_start..suffix_end].to_ascii_lowercase().as_str() {
        "t" if is_negated => (suffix_end, suffix_end),
        "s" | "d" | "m" | "ll" | "re" | "ve" => (word.end, suffix_end),
        _ => unchanged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<String> {
        tokenize(text).map(|token| token.text).collect()
    }

    #[test]
    fn splits_words_and_compounds() {
        assert_eq!(
            texts("Read example.com/user_name, v2 (3.14)!"),
            ["read", "example", "com", "user", "name", "v2", "3", "14"]
        );
        assert!(texts(" \t\n--- … 🎉 \u{301}").is_empty());
    }

    #[test]
    fn applies_contractions() {
        assert_eq!(
            texts("Don’t we'll Jon's CAN'T"),
            ["dont", "we", "jon", "cant"]
        );
        assert_eq!(
            texts("l'avion O'Brien it' 'quoted'"),
            ["l", "avion", "o", "brien", "it", "quoted"]
        );
        assert_eq!(texts("п'ять"), ["п", "ять"]);
    }

    #[test]
    fn pairs_unspaced_scripts() {
        assert_eq!(texts("東京都"), ["東京", "京都", "都"]);
        assert_eq!(texts("東京 都"), ["東京", "京", "都"]);
        assert_eq!(texts("学校에서"), ["学校", "校에", "에서", "서"]);
        assert_eq!(
            texts("ジョン・スミス"),
            ["ジョ", "ョン", "ン", "スミ", "ミス", "ス"]
        );
        // The vowel sign belongs to the first character.
        assert_eq!(texts("ที่นี่"), ["ที่นี่", "นี่"]);
    }

    #[test]
    fn separates_scripts_within_a_run() {
        assert_eq!(texts("iPhone15を3月"), ["iphone15", "を", "3", "月"]);
    }

    #[test]
    fn ranges_point_into_the_original() {
        let text = "¡Ça, Ｔｏｋｙｏ ｶﾞｷ!";
        let found: Vec<_> = tokenize(text)
            .map(|token| (token.text, &text[token.range]))
            .collect();
        assert_eq!(
            found,
            [
                ("ca".to_owned(), "Ça"),
                ("tokyo".to_owned(), "Ｔｏｋｙｏ"),
                ("ガキ".to_owned(), "ｶﾞｷ"),
                ("キ".to_owned(), "ｷ"),
            ]
        );
    }

    #[test]
    fn cuts_long_words_at_a_character() {
        assert_eq!(texts(&"x".repeat(5000)), ["x".repeat(MAX_WORD_BYTES)]);
        assert_eq!(texts(&"й".repeat(5000)), ["й".repeat(MAX_WORD_BYTES / 2)]);
    }
}
