//! Splitting text into positioned tokens. Each token occupies exactly one position.

use std::ops::Range;

use super::fold::{extends_word, fold, only_char};
use super::runs::{Class, Run, Runs};

/// Longest folded word or character that is kept, in bytes. Anything longer (encoded data, a
/// letter with hundreds of marks) is cut to this length on both the page and the query side, so
/// it is still found. It keeps such junk cheap.
pub(super) const MAX_WORD_BYTES: usize = 255;

/// One position of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Token {
    /// The folded text: a word, or a pair of characters.
    pub(super) text: String,
    /// The words inside a `camelCase` name, which are found as well.
    pub(super) parts: Vec<String>,
    /// The bytes of the original text it came from.
    pub(super) range: Range<usize>,
    pub(super) kind: TokenKind,
}

impl Token {
    /// The bytes of the original that `wanted`, the text or a beginning of it, stands for. For a word
    /// that is always the whole word.
    pub(super) fn range_of(&self, wanted: &str) -> Range<usize> {
        match self.kind {
            TokenKind::Pair(first) if wanted.len() <= first.folded_len => {
                self.range.start..first.end
            }
            TokenKind::Pair(_) | TokenKind::Word | TokenKind::Last => self.range.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenKind {
    /// A word of a script that puts spaces between words.
    Word,
    /// A character of a script that does not, paired with the next one.
    Pair(FirstCharacter),
    /// The last character of a run of such characters, or the only one.
    Last,
}

/// The first character of a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FirstCharacter {
    /// How many bytes of the token's text it is.
    pub(super) folded_len: usize,
    /// Where it ends in the original text.
    pub(super) end: usize,
}

/// Tokens that belong together: a word, a compound such as `user_name` or `192.168.1.20`, or a
/// run of characters without spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) tokens: Vec<Token>,
    /// The spelling in one word, if the group is a compound. It is found at the first token.
    pub(super) joined: Option<Joined>,
}

/// A compound written as one word: `username`. A dot stays where digits would run together, so
/// different addresses, dates and versions stay different: `192.168.1.20`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Joined {
    pub(super) text: String,
    pub(super) range: Range<usize>,
}

impl Joined {
    /// Whether no other sequence of words is written the same way.
    pub(super) fn is_unambiguous(&self) -> bool {
        self.text.contains('.')
    }
}

/// The token groups of `text`, in order. None is empty.
pub(super) fn groups(text: &str) -> impl Iterator<Item = Group> {
    let mut runs = Runs::new(text).peekable();
    std::iter::from_fn(move || {
        let first = runs.next()?;
        if first.class == Class::Unspaced {
            return Some(Group {
                tokens: pair_tokens(text, first.range),
                joined: None,
            });
        }
        if first.class == Class::Symbol {
            return Some(Group {
                tokens: word_token(text, first.range).into_iter().collect(),
                joined: None,
            });
        }
        let mut compound = Compound::new(text, first);
        while let Some(next) = runs.next_if(|next| compound.accepts(next)) {
            compound.push(next);
        }
        Some(compound.finish())
    })
    .filter(|group| !group.tokens.is_empty())
}

/// Whether there is anything in a text that a page can be found by. One of punctuation alone has nothing.
pub(super) fn has_words(text: &str) -> bool {
    groups(text).next().is_some()
}

/// A compound being read.
struct Compound<'a> {
    text: &'a str,
    words: Vec<Run>,
    last_separator: Option<char>,
}

impl<'a> Compound<'a> {
    fn new(text: &'a str, first: Run) -> Self {
        Self {
            text,
            words: vec![first],
            last_separator: None,
        }
    }

    /// Whether `next` continues the compound.
    fn accepts(&self, next: &Run) -> bool {
        let (Some(last), Class::Spaced) = (self.words.last(), next.class) else {
            return false;
        };
        let Some(separator) = self.separator_before(next) else {
            return false;
        };
        let is_uniform = self.last_separator.is_none_or(|c| c == separator);
        let around = [last, next].map(|run| &self.text[run.range.clone()]);
        match separator {
            // Paths and `host:port` stay apart, so that the host is found by itself.
            '/' => is_uniform && around.iter().all(|word| is_short_number(word, 10)),
            ':' => is_uniform && around.iter().all(|word| is_short_number(word, 16)),
            '.' | '-' | '_' | '\u{2010}' | '\u{2011}' => {
                !matches!(self.last_separator, Some('/' | ':'))
            }
            _ => false,
        }
    }

    fn push(&mut self, next: Run) {
        self.last_separator = self.separator_before(&next);
        self.words.push(next);
    }

    /// The character between the compound so far and `next`, if it is a single one.
    fn separator_before(&self, next: &Run) -> Option<char> {
        let last = self.words.last()?;
        only_char(&self.text[last.resume..next.range.start])
    }

    fn finish(self) -> Group {
        let tokens: Vec<Token> = self
            .words
            .into_iter()
            .filter_map(|run| word_token(self.text, run.range))
            .collect();
        Group {
            joined: join(&tokens),
            tokens,
        }
    }
}

fn join(tokens: &[Token]) -> Option<Joined> {
    let [first, .., last] = tokens else {
        return None;
    };
    let mut text = String::new();
    for token in tokens {
        if text.ends_with(char::is_numeric) && token.text.starts_with(char::is_numeric) {
            text.push('.');
        }
        text.push_str(&token.text);
        if text.len() > MAX_WORD_BYTES {
            break;
        }
    }
    Some(Joined {
        text: cap(text),
        range: first.range.start..last.range.end,
    })
}

/// A piece of a date, time, or hardware or IPv6 address.
fn is_short_number(word: &str, radix: u32) -> bool {
    word.len() <= 4 && word.chars().all(|c| c.is_digit(radix))
}

fn word_token(text: &str, range: Range<usize>) -> Option<Token> {
    let raw = &text[range.clone()];
    let folded = fold_capped(raw);
    (!folded.is_empty()).then(|| Token {
        text: folded,
        parts: name_parts(raw),
        range,
        kind: TokenKind::Word,
    })
}

/// The words of a `camelCase` name, or nothing if `name` is not one. Single letters are left out.
fn name_parts(name: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut before = None;
    let mut chars = name.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|(_, next)| *next);
        if before.is_some_and(|before| starts_part(before, c, next)) {
            parts.push(&name[start..at]);
            start = at;
        }
        before = Some(c);
    }
    if parts.is_empty() {
        return Vec::new();
    }
    parts.push(&name[start..]);
    let mut parts: Vec<String> = parts.into_iter().map(fold_capped).collect();
    parts.retain(|part| part.chars().nth(1).is_some());
    parts
}

/// Whether a new word begins at `c`: at the `N` of `userName`, and at the `S` of `HTTPServer`.
fn starts_part(before: char, c: char, next: Option<char>) -> bool {
    c.is_uppercase()
        && (before.is_lowercase()
            || (before.is_uppercase() && next.is_some_and(char::is_lowercase)))
}

fn pair_tokens(text: &str, range: Range<usize>) -> Vec<Token> {
    let characters: Vec<(String, Range<usize>)> = characters(&text[range.clone()])
        .map(|at| {
            let at = range.start + at.start..range.start + at.end;
            (fold_capped(&text[at.clone()]), at)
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
                parts: Vec::new(),
                range: range.start..second_range.end,
                kind: TokenKind::Pair(FirstCharacter {
                    folded_len: first.len(),
                    end: range.end,
                }),
            },
            None => Token {
                text: first.clone(),
                parts: Vec::new(),
                range: range.clone(),
                kind: TokenKind::Last,
            },
        })
        .collect()
}

/// The characters of a text without spaces, as people count them: a letter with its marks, or a
/// Korean syllable however it is written.
fn characters(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut before = None;
    let mut starts = text.char_indices().filter_map(move |(at, c)| {
        let is_joined = before.is_some_and(|before| continues_character(before, c));
        before = Some(c);
        (!is_joined).then_some(at)
    });
    let mut start = starts.next();
    std::iter::from_fn(move || {
        let from = start?;
        start = starts.next();
        Some(from..start.unwrap_or(text.len()))
    })
}

/// Whether `c` belongs to the character that `before` is part of.
fn continues_character(before: char, c: char) -> bool {
    // Burmese and Khmer write the letter after these below the one before.
    let is_stacked = matches!(before, '\u{1039}' | '\u{17D2}');
    is_stacked
        || extends_word(c)
        || matches!(c,
            // Thai and Lao: the vowel "am", which is not a mark by Unicode's count.
            '\u{0E33}' | '\u{0EB3}'
            // Korean vowels and finals written one by one, and half-width voicing marks.
            | '\u{1160}'..='\u{11FF}' | '\u{D7B0}'..='\u{D7FF}' | '\u{FF9E}' | '\u{FF9F}')
}

fn fold_capped(raw: &str) -> String {
    cap(fold(raw))
}

fn cap(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(MAX_WORD_BYTES));
    text
}

#[cfg(test)]
#[path = "token_tests.rs"]
mod tests;
