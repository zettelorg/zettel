//! Parsing what a user typed into a query.

use std::ops::Range;

use super::fold::is_apostrophe;
use super::lexeme::{Lexeme, stem_text};
use super::token::{Token, TokenKind, tokenize};

/// The most words a query can have. Further words are ignored, which can only find more pages.
const MAX_WORDS: usize = 64;
/// A shorter unfinished word is not used as a prefix: it would match nearly every page, at the
/// cost of reading most of the index.
const MIN_PREFIX_CHARS: usize = 2;

/// Common words that say little about what is wanted, folded. They are only ignored outside
/// quotes and next to other words, so treating a foreign word as one can only find more pages.
const FILLER_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "can", "do", "does", "dont", "for",
    "from", "how", "i", "if", "in", "into", "is", "it", "its", "me", "my", "of", "on", "or", "our",
    "that", "the", "their", "then", "there", "these", "they", "this", "to", "was", "we", "were",
    "what", "when", "where", "which", "who", "why", "will", "with", "you", "your",
];

/// Whether the user may still be typing the last word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LastWord {
    /// Search as you type: a last word that touches the end of the input also matches longer
    /// words. A single letter there is ignored while other words are present.
    InProgress,
    /// The query was submitted: match it as written.
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedQuery {
    Search(SearchQuery),
    Nothing(NothingToSearch),
}

/// Why an input is not a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NothingToSearch {
    /// It has no letters or digits.
    NoWords,
    /// It only says what to exclude, which would match almost every page.
    OnlyExclusions,
}

/// A query with at least one required word. Pages match if they contain every required phrase and
/// no excluded one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub(super) required: Vec<Phrase>,
    pub(super) excluded: Vec<Phrase>,
}

/// Steps at fixed distances from each other. Never empty; usually a single word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Phrase {
    pub(super) steps: Vec<Step>,
}

/// What must be found at one position: any of the operands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Step {
    /// The position relative to the start of the phrase.
    pub(super) offset: usize,
    pub(super) operands: Vec<Operand>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Operand {
    Whole(Lexeme),
    /// Any word, or pair of characters, that starts with this folded text.
    Prefix(String),
}

impl Step {
    /// The bytes of the original text that `token` matches with, if it does.
    pub(super) fn matched_range(&self, token: &Token) -> Option<Range<usize>> {
        self.operands
            .iter()
            .find_map(|operand| operand.matched_range(token))
    }
}

impl Operand {
    fn matched_range(&self, token: &Token) -> Option<Range<usize>> {
        let is_match = match self {
            Self::Whole(lexeme) => lexeme.is_in(token),
            Self::Prefix(prefix) => token.text.starts_with(prefix.as_str()),
        };
        is_match.then(|| match (self, token.kind) {
            (Self::Prefix(_), TokenKind::Pair { first_end }) => token.range.start..first_end,
            (Self::Prefix(_), TokenKind::Word | TokenKind::Last) | (Self::Whole(_), _) => {
                token.range.clone()
            }
        })
    }
}

/// Parses any input. Words must all match, in any order and inflection; `"quoted words"` must
/// match as written and in sequence; `-word` and `-"quoted words"` exclude pages containing exactly
/// that. An unclosed quote extends to the end.
///
/// No input is an error: punctuation separates words, and there are no operators to get wrong.
#[must_use]
pub fn parse_query(input: &str, last_word: LastWord) -> ParsedQuery {
    let mut draft = Draft::default();
    for clause in (Clauses { rest: input }) {
        if draft.add(&clause, last_word) == Capacity::Used {
            break;
        }
    }
    draft.finish()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capacity {
    Left,
    Used,
}

/// Whether a phrase narrows the search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Content,
    /// Only common words.
    Filler,
}

/// What the end of a phrase is, for search as you type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Settled,
    /// The last word is a single letter of an unfinished word.
    SingleLetter,
}

#[derive(Debug, Default)]
struct Draft {
    required: Vec<(Phrase, Role)>,
    excluded: Vec<Phrase>,
    words: usize,
    ending: Option<Ending>,
}

impl Draft {
    fn add(&mut self, clause: &Clause<'_>, last_word: LastWord) -> Capacity {
        let capacity = MAX_WORDS - self.words;
        // One more than fits, to notice a clause that does not.
        let tokens: Vec<Token> = tokenize(clause.text).take(capacity + 1).collect();
        let fits = tokens.len() <= capacity;
        let used = tokens.len().min(capacity);
        let mut steps = steps(&tokens[..used], clause.wanted_spelling());
        if steps.is_empty() {
            return if fits { Capacity::Left } else { Capacity::Used };
        }
        self.words += used;
        match clause.polarity {
            Polarity::Required => {
                let role = clause.role(&tokens[..used], last_word);
                if fits && clause.is_in_progress(&tokens, last_word) {
                    self.ending = Some(extend_last_word(&mut steps));
                }
                self.required.push((Phrase { steps }, role));
            }
            // A shortened exclusion would exclude more than was asked.
            Polarity::Excluded if fits => self.excluded.push(Phrase { steps }),
            Polarity::Excluded => {}
        }
        if fits { Capacity::Left } else { Capacity::Used }
    }

    fn finish(mut self) -> ParsedQuery {
        self.drop_single_letter();
        let has_content = self.required.iter().any(|(_, role)| *role == Role::Content);
        let mut required: Vec<Phrase> = Vec::new();
        for (phrase, role) in self.required {
            let is_wanted = role == Role::Content || !has_content;
            if is_wanted && !required.contains(&phrase) {
                required.push(phrase);
            }
        }
        if !required.is_empty() {
            return ParsedQuery::Search(SearchQuery {
                required,
                excluded: self.excluded,
            });
        }
        ParsedQuery::Nothing(if self.excluded.is_empty() {
            NothingToSearch::NoWords
        } else {
            NothingToSearch::OnlyExclusions
        })
    }

    /// Ignores an unfinished word of one letter unless it is all there is. Matching it as a word
    /// would make the results vanish at the start of every new word.
    fn drop_single_letter(&mut self) {
        if self.ending != Some(Ending::SingleLetter) {
            return;
        }
        let phrases = self.required.len();
        if let Some((phrase, _)) = self.required.last_mut() {
            if phrase.steps.len() > 1 {
                phrase.steps.pop();
            } else if phrases > 1 {
                self.required.pop();
            }
        }
    }
}

fn steps(tokens: &[Token], spelling: Spelling) -> Vec<Step> {
    let mut steps = Vec::with_capacity(tokens.len());
    let mut previous = None;
    for (offset, token) in tokens.iter().enumerate() {
        let operands = match (token.kind, previous) {
            // The pair before it covers this character already.
            (TokenKind::Last, Some(TokenKind::Pair { .. })) => Vec::new(),
            (TokenKind::Last, _) => vec![Operand::Prefix(token.text.clone())],
            (TokenKind::Pair { .. } | TokenKind::Word, _) => word_operands(token, spelling),
        };
        previous = Some(token.kind);
        if !operands.is_empty() {
            steps.push(Step { offset, operands });
        }
    }
    steps
}

/// The word itself, and if inflections are welcome also its stem, both as a word of its own and
/// as the stem of others.
fn word_operands(token: &Token, spelling: Spelling) -> Vec<Operand> {
    let mut lexemes = vec![Lexeme::Exact(token.text.clone())];
    let stem = match spelling {
        Spelling::AnyInflection => stem_text(token),
        Spelling::AsTyped => None,
    };
    if let Some(stem) = stem {
        if stem != token.text {
            lexemes.push(Lexeme::Exact(stem.clone()));
        }
        lexemes.push(Lexeme::Stem(stem));
    }
    lexemes.into_iter().map(Operand::Whole).collect()
}

/// Lets the last word match longer words too.
fn extend_last_word(steps: &mut [Step]) -> Ending {
    let operand = steps.last_mut().and_then(|step| step.operands.first_mut());
    if let Some(operand) = operand
        && let Operand::Whole(Lexeme::Exact(text)) = operand
    {
        if text.chars().count() < MIN_PREFIX_CHARS {
            return Ending::SingleLetter;
        }
        *operand = Operand::Prefix(std::mem::take(text));
    }
    Ending::Settled
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Polarity {
    Required,
    Excluded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    AnyInflection,
    AsTyped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Boundary {
    /// Something follows the clause, or its quote was closed.
    Closed,
    /// The input ends within the clause.
    Open,
}

/// A stretch of input between spaces or between quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clause<'a> {
    text: &'a str,
    polarity: Polarity,
    spelling: Spelling,
    boundary: Boundary,
}

impl Clause<'_> {
    /// An exclusion hides pages, so it never reaches beyond what was typed.
    fn wanted_spelling(&self) -> Spelling {
        match self.polarity {
            Polarity::Required => self.spelling,
            Polarity::Excluded => Spelling::AsTyped,
        }
    }

    /// Whether the user may still be typing the last of `tokens`.
    fn is_in_progress(&self, tokens: &[Token], last_word: LastWord) -> bool {
        let is_open = self.boundary == Boundary::Open && last_word == LastWord::InProgress;
        is_open
            && tokens.last().is_some_and(|token| {
                token.kind == TokenKind::Word
                    && self.text[token.range.end..].chars().all(is_apostrophe)
            })
    }

    fn role(&self, tokens: &[Token], last_word: LastWord) -> Role {
        let is_filler = self.spelling == Spelling::AnyInflection
            && !self.is_in_progress(tokens, last_word)
            && tokens
                .iter()
                .all(|token| FILLER_WORDS.contains(&token.text.as_str()));
        if is_filler {
            Role::Filler
        } else {
            Role::Content
        }
    }
}

struct Clauses<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Clauses<'a> {
    type Item = Clause<'a>;

    fn next(&mut self) -> Option<Clause<'a>> {
        let (polarity, rest) = split_polarity(self.rest.trim_start());
        let first = rest.chars().next()?;
        let (spelling, body, end) = if is_quote(first) {
            let body = &rest[first.len_utf8()..];
            (Spelling::AsTyped, body, body.find(is_quote))
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || is_quote(c));
            (Spelling::AnyInflection, rest, end)
        };
        let (text, after) = body.split_at(end.unwrap_or(body.len()));
        self.rest = match spelling {
            Spelling::AsTyped => after.strip_prefix(is_quote).unwrap_or(after),
            Spelling::AnyInflection => after,
        };
        Some(Clause {
            text,
            polarity,
            spelling,
            boundary: end.map_or(Boundary::Open, |_| Boundary::Closed),
        })
    }
}

/// A single dash directly before a word or quote excludes it. Other dashes are punctuation, which
/// keeps `--force` and `a - b` searchable.
fn split_polarity(clause: &str) -> (Polarity, &str) {
    let rest = clause.trim_start_matches('-');
    let excludes = clause.len() - rest.len() == 1 && !rest.starts_with(char::is_whitespace);
    let polarity = if excludes {
        Polarity::Excluded
    } else {
        Polarity::Required
    };
    (polarity, rest.trim_start())
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\u{201C}'..='\u{201F}' | '«' | '»' | '\u{FF02}')
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
