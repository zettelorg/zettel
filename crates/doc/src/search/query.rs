//! Parsing what a user typed into a query.

use super::clause::{Boundary, Clause, Clauses, Polarity, Spelling};
use super::fold::is_apostrophe;
use super::lexeme::Lexeme;
use super::stem::stem;
use super::token::{Joined, Token, TokenKind, groups};

/// The most words a query can have. Further words are ignored, which can only find more pages.
const MAX_WORDS: usize = 64;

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

/// Something to look for: words at fixed distances from each other, usually just one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Phrase {
    /// Never empty.
    pub(super) steps: Vec<Step>,
    /// If the phrase is a compound, its spelling in one word, which is an alternative to the
    /// steps. It is found regardless of positions, so also at the end of a very long page.
    pub(super) joined: Option<Step>,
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
    /// Any lexeme of the same kind that starts with this one.
    Prefix(Lexeme),
}

/// Parses any input. Words must all match, in any order and inflection; `"quoted words"` must
/// match as written and in sequence; `-word` and `-"quoted words"` exclude pages containing exactly
/// that. An unclosed quote extends to the end.
///
/// No input is an error: punctuation separates words, and there are no operators to get wrong.
#[must_use]
pub fn parse_query(input: &str, last_word: LastWord) -> ParsedQuery {
    let mut draft = Draft::default();
    for clause in Clauses::new(input) {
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
    /// A common word.
    Filler,
}

/// What the end of an unfinished phrase is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Settled,
    /// The first letter of an unfinished word.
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
        let is_open = clause.boundary == Boundary::Open && last_word == LastWord::InProgress;
        let text = if is_open {
            self.without_unfinished_syllable(clause.text)
        } else {
            clause.text
        };
        let Some(read) = Read::new(text, MAX_WORDS - self.words) else {
            return Capacity::Left;
        };
        if read.tokens.is_empty() {
            return Capacity::Used;
        }
        let is_unfinished = is_open && read.capacity == Capacity::Left && read.ends(text);
        let mut phrase = Phrase::new(&read, clause.wanted_spelling());
        match (clause.polarity, read.capacity) {
            (Polarity::Required, _) => {
                let role = if is_unfinished {
                    self.ending = Some(phrase.extend_last_word(clause.spelling));
                    Role::Content
                } else {
                    role(&read.tokens, clause.spelling)
                };
                self.required.push((phrase, role));
            }
            (Polarity::Excluded, Capacity::Left) => self.excluded.push(phrase),
            // A shortened exclusion would exclude more than was asked.
            (Polarity::Excluded, Capacity::Used) => {}
        }
        self.words += read.tokens.len();
        read.capacity
    }

    /// Leaves out a Korean consonant or vowel at the end that is not part of a syllable yet, unless
    /// there is nothing else to look for.
    fn without_unfinished_syllable<'a>(&self, text: &'a str) -> &'a str {
        match text.strip_suffix(is_lone_jamo) {
            Some(rest) if !(rest.is_empty() && self.required.is_empty()) => rest,
            Some(_) | None => text,
        }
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

/// Keyboards produce these while a syllable is composed. Finished syllables never contain them.
fn is_lone_jamo(c: char) -> bool {
    matches!(c, '\u{3131}'..='\u{318E}' | '\u{FFA1}'..='\u{FFDC}')
}

/// A word on its own can be filler. In a compound such as `to-do` it means something.
fn role(tokens: &[Token], spelling: Spelling) -> Role {
    match (spelling, tokens) {
        (Spelling::AnyInflection, [token]) if FILLER_WORDS.contains(&token.text.as_str()) => {
            Role::Filler
        }
        _ => Role::Content,
    }
}

/// The words of a clause, as far as there is room for them.
struct Read {
    /// Never empty, unless there was no room at all.
    tokens: Vec<Token>,
    /// Set if the clause is a single compound.
    joined: Option<Joined>,
    capacity: Capacity,
}

impl Read {
    /// Reads up to `room` words. `None` if there are none in `text`.
    fn new(text: &str, room: usize) -> Option<Self> {
        let mut groups = groups(text);
        let first = groups.next()?;
        let (mut tokens, mut joined) = (first.tokens, first.joined);
        for group in groups {
            joined = None;
            tokens.extend(group.tokens);
            if tokens.len() > room {
                break;
            }
        }
        let capacity = if tokens.len() > room {
            tokens.truncate(room);
            joined = None;
            Capacity::Used
        } else {
            Capacity::Left
        };
        Some(Self {
            tokens,
            joined,
            capacity,
        })
    }

    /// Whether the last word touches the end of `text`.
    fn ends(&self, text: &str) -> bool {
        self.tokens
            .last()
            .is_some_and(|token| text[token.range.end..].chars().all(is_apostrophe))
    }
}

impl Phrase {
    fn new(read: &Read, spelling: Spelling) -> Self {
        let joined = read.joined.as_ref().filter(|joined| match spelling {
            Spelling::AnyInflection => true,
            // As typed, `wi-fi` is not `wifi`.
            Spelling::AsTyped => joined.is_unambiguous(),
        });
        Self {
            steps: steps(&read.tokens, spelling),
            joined: joined.map(|joined| Step {
                offset: 0,
                operands: word_operands(&joined.text, spelling),
            }),
        }
    }

    /// Whether the phrase asks for words in order, which takes positions.
    pub(super) fn is_sequence(&self) -> bool {
        self.steps.len() > 1
    }

    /// Lets the last word match longer words too. Digits are taken as typed: `Milestone 5` is
    /// complete, and `5` would match too many other numbers.
    fn extend_last_word(&mut self, spelling: Spelling) -> Ending {
        if let Some(joined) = &mut self.joined {
            joined.extend(spelling);
        }
        let Some(last) = self.steps.last_mut() else {
            return Ending::Settled;
        };
        match last.only_character() {
            None => last.extend(spelling),
            Some(c) if c.is_numeric() => {}
            Some(_) => return Ending::SingleLetter,
        }
        Ending::Settled
    }
}

impl Step {
    /// The typed word, if it has one character only.
    fn only_character(&self) -> Option<char> {
        let Some(Operand::Whole(Lexeme::Exact(text))) = self.operands.first() else {
            return None;
        };
        let mut characters = text.chars();
        characters.next().filter(|_| characters.next().is_none())
    }

    /// Turns the typed word, which is the first operand, into a prefix, also of parts of names if
    /// the word may be one.
    fn extend(&mut self, spelling: Spelling) {
        let Some(Operand::Whole(Lexeme::Exact(text))) = self.operands.first() else {
            return;
        };
        let text = text.clone();
        self.operands
            .retain(|operand| !matches!(operand, Operand::Whole(Lexeme::Part(_))));
        if let Some(first) = self.operands.first_mut() {
            *first = Operand::Prefix(Lexeme::Exact(text.clone()));
        }
        if spelling == Spelling::AnyInflection && may_be_part(&text) {
            self.operands.push(Operand::Prefix(Lexeme::Part(text)));
        }
    }
}

/// Whether `word` could be inside a `camelCase` name. That takes a script with capitals, and no
/// dot, which only compounds have.
fn may_be_part(word: &str) -> bool {
    word.contains(char::is_lowercase) && !word.contains('.') && word.chars().nth(1).is_some()
}

fn steps(tokens: &[Token], spelling: Spelling) -> Vec<Step> {
    let mut steps = Vec::with_capacity(tokens.len());
    let mut previous = None;
    for (offset, token) in tokens.iter().enumerate() {
        let operands = match (token.kind, previous) {
            // The pair before it covers this character already.
            (TokenKind::Last, Some(TokenKind::Pair(_))) => Vec::new(),
            (TokenKind::Last, _) => vec![Operand::Prefix(Lexeme::Exact(token.text.clone()))],
            (TokenKind::Pair(_) | TokenKind::Word, _) => word_operands(&token.text, spelling),
        };
        previous = Some(token.kind);
        if !operands.is_empty() {
            steps.push(Step { offset, operands });
        }
    }
    steps
}

/// The word itself, and if inflections are welcome also its stem, both as a word of its own and
/// as the stem of others. The stem also covers parts of names; words without one look there
/// themselves.
fn word_operands(word: &str, spelling: Spelling) -> Vec<Operand> {
    let mut lexemes = vec![Lexeme::Exact(word.to_owned())];
    match (spelling, stem(word)) {
        (Spelling::AsTyped, _) => {}
        (Spelling::AnyInflection, Some(stem)) => {
            if stem != word {
                lexemes.push(Lexeme::Exact(stem.clone()));
            }
            lexemes.push(Lexeme::Stem(stem));
        }
        (Spelling::AnyInflection, None) => {
            if may_be_part(word) {
                lexemes.push(Lexeme::Part(word.to_owned()));
            }
        }
    }
    lexemes.into_iter().map(Operand::Whole).collect()
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
