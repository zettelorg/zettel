//! Splitting text into runs of word characters.

use std::ops::Range;

use super::fold::{ZERO_WIDTH_SPACE, extends_word, is_apostrophe};
use super::symbol::{emoji_len, is_emoji};

/// A maximal stretch of word characters of one class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) range: Range<usize>,
    /// Where the text after the run begins. Later than the end of `range` if a contraction was
    /// dropped.
    pub(super) resume: usize,
    pub(super) class: Class,
}

/// What a run is made of: whether its script puts spaces between words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    Spaced,
    Unspaced,
    /// One emoji.
    Symbol,
}

impl Class {
    pub(super) fn of(c: char) -> Self {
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
            _ if is_emoji(c) => Self::Symbol,
            _ => Self::Spaced,
        }
    }
}

/// Whether a folded word is of a script without spaces between words. Such a word is only a pair of
/// characters, and means little without the ones next to it.
#[must_use]
pub fn is_unspaced(word: &str) -> bool {
    word.starts_with(|c| Class::of(c) == Class::Unspaced)
}

/// The runs of a text, in order.
#[derive(Debug)]
pub(super) struct Runs<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Runs<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }
}

impl Iterator for Runs<'_> {
    type Item = Run;

    fn next(&mut self) -> Option<Run> {
        let start = self.at + self.text[self.at..].find(starts_word)?;
        let class = Class::of(self.text[start..].chars().next()?);
        let end = run_end(self.text, start, class);
        let (end, resume) = match class {
            Class::Spaced => split_contraction(self.text, start..end),
            Class::Unspaced | Class::Symbol => (end, end),
        };
        self.at = resume;
        Some(Run {
            range: start..end,
            resume,
            class,
        })
    }
}

fn starts_word(c: char) -> bool {
    (c.is_alphanumeric() && !is_apostrophe(c)) || is_emoji(c)
}

fn continues(c: char, class: Class) -> bool {
    extends_word(c)
        || (starts_word(c) && Class::of(c) == class)
        || (c == ZERO_WIDTH_SPACE && class == Class::Unspaced)
}

fn run_end(text: &str, start: usize, class: Class) -> usize {
    if class == Class::Symbol {
        return start + emoji_len(&text[start..]);
    }
    text[start..]
        .find(|c| !continues(c, class))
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
    match text[suffix_start..suffix_end].to_ascii_lowercase().as_str() {
        "t" if can_be_negated(&text[word.clone()]) => (suffix_end, suffix_end),
        "s" | "d" | "m" | "ll" | "re" | "ve" => (word.end, suffix_end),
        _ => unchanged,
    }
}

fn can_be_negated(word: &str) -> bool {
    word.ends_with(['n', 'N'])
}

/// What is before the `'t` of an `n't` at the end of `text`. If more letters follow there, it is no contraction, and
/// the `t` begins a word of its own: `an'table`.
pub(super) fn before_negation(text: &str) -> Option<&str> {
    let before = text.strip_suffix(['t', 'T'])?.strip_suffix(is_apostrophe)?;
    can_be_negated(before).then_some(before)
}
