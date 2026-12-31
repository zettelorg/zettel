//! Parsing what a user typed into a query.

use std::cmp::Ordering;

use super::clause::{Boundary, Clause, Clauses, Polarity, Spelling};
use super::fold::{is_apostrophe, only_char};
use super::kin::kin;
use super::lexeme::Lexeme;
use super::runs::before_negation;
use super::stem::stem;
use super::token::{Joined, Token, TokenKind, groups};

/// The most words a query can have. Further words are ignored, which can only find more pages.
const MAX_WORDS: usize = 64;

/// Common words that say little about what is wanted, folded, one on each line. People write in more than
/// one language, often in the same workspace, so the lists count together. They are only optional
/// outside quotes and next to other words, so a word that means something else in another language can only
/// find more pages, and still counts a little.
const FILLER_WORDS: [&str; 2] = [
    include_str!("../data/filler-words-de.txt"),
    include_str!("../data/filler-words-en.txt"),
];

/// "How long" is a question, and "long" alone is a word like any other.
const HOW: [&str; 2] = ["how", "wie"];
const AFTER_HOW: [&str; 8] = [
    "long", "often", "far", "big", "lange", "oft", "weit", "gross",
];

/// Whether the user may still be typing the last word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LastWord {
    /// Search as you type: a last word that touches the end of the input also matches longer
    /// words. A single letter there is not required next to other words.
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
    /// Typed words that a page need not have, each with the number of required phrases before it.
    pub(super) optional: Vec<(usize, Phrase)>,
    pub(super) excluded: Vec<Phrase>,
}

/// Something to look for: words at fixed distances from each other, usually just one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Phrase {
    /// Never empty.
    pub(super) steps: Vec<Step>,
    /// If the phrase is a compound, or may be a contraction, its spelling in one word, which is an
    /// alternative to the steps.
    pub(super) joined: Option<Step>,
    pub(super) spelling: Spelling,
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

/// Whether somebody wants some words exactly as they are typed, or not at all: there are quotes, or a dash that excludes.
#[must_use]
pub fn is_exact(input: &str) -> bool {
    Clauses::new(input).any(|clause| match (clause.polarity, clause.spelling) {
        (Polarity::Required, Spelling::AnyInflection) => false,
        (Polarity::Excluded, _) | (Polarity::Required, Spelling::AsTyped) => true,
    })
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
    /// A common word. It is only asked for if there is nothing else.
    Filler,
    /// The first letter of an unfinished word next to other words. Asking for it would make the
    /// results vanish at the start of every new word.
    Letter,
}

#[derive(Debug, Default)]
struct Draft {
    required: Vec<(Phrase, Role)>,
    excluded: Vec<Phrase>,
    words: usize,
    /// Whether the word before asks how something is.
    follows_how: bool,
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
        let spelling = clause.wanted_spelling();
        match (clause.polarity, read.capacity) {
            (Polarity::Required, _) if is_unfinished => {
                let before = self.required.len();
                self.required
                    .push(Phrase::unfinished(&read, text, spelling, before));
            }
            (Polarity::Required, _) => {
                let role = role(&read.tokens, clause.spelling, self.follows_how);
                self.required.push((Phrase::new(&read, spelling), role));
            }
            (Polarity::Excluded, Capacity::Left) => {
                self.excluded.push(Phrase::new(&read, spelling));
            }
            // A shortened exclusion would exclude more than was asked.
            (Polarity::Excluded, Capacity::Used) => {}
        }
        self.words += read.tokens.len();
        self.follows_how = is_how(&read.tokens);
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

    fn finish(self) -> ParsedQuery {
        let has_content = self.required.iter().any(|(_, role)| *role == Role::Content);
        let mut required: Vec<Phrase> = Vec::new();
        let mut optional: Vec<(usize, Phrase)> = Vec::new();
        for (phrase, role) in self.required {
            let is_wanted = match role {
                Role::Content => true,
                Role::Filler => !has_content,
                Role::Letter => false,
            };
            if !is_wanted {
                optional.push((required.len(), phrase));
            } else if !required.contains(&phrase) {
                required.push(phrase);
            }
        }
        if !required.is_empty() {
            return ParsedQuery::Search(SearchQuery {
                required,
                optional,
                excluded: self.excluded,
            });
        }
        ParsedQuery::Nothing(if self.excluded.is_empty() {
            NothingToSearch::NoWords
        } else {
            NothingToSearch::OnlyExclusions
        })
    }
}

/// Keyboards produce these while a syllable is composed. Finished syllables never contain them.
fn is_lone_jamo(c: char) -> bool {
    matches!(c, '\u{3131}'..='\u{318E}' | '\u{FFA1}'..='\u{FFDC}')
}

/// Whether a folded word is a common one, such as "the" or "ist", that says little about what is wanted.
#[must_use]
pub fn is_filler(word: &str) -> bool {
    FILLER_WORDS.iter().any(|list| has_line(list, word))
}

/// Whether a list has this line. It is in order, and halved again and again, because every word of every title is looked
/// for in it. The lines that explain it come first, with a `#`, which stands before every letter.
fn has_line(mut list: &str, word: &str) -> bool {
    while !list.is_empty() {
        let (before, _) = list.split_at(list.floor_char_boundary(list.len() / 2));
        let (earlier, rest) = list.split_at(before.rfind('\n').map_or(0, |at| at + 1));
        let (line, later) = rest.split_once('\n').unwrap_or((rest, ""));
        list = match word.cmp(line) {
            Ordering::Less => earlier,
            Ordering::Equal => return true,
            Ordering::Greater => later,
        };
    }
    false
}

/// A word on its own can be filler. In a compound such as `to-do` it means something.
fn role(tokens: &[Token], spelling: Spelling, follows_how: bool) -> Role {
    let is_asked = |word: &str| follows_how && AFTER_HOW.contains(&word);
    match (spelling, tokens) {
        (Spelling::AnyInflection, [token]) if is_filler(&token.text) || is_asked(&token.text) => {
            Role::Filler
        }
        _ => Role::Content,
    }
}

/// Whether the last of some words asks how something is.
fn is_how(tokens: &[Token]) -> bool {
    let last = tokens.last();
    last.is_some_and(|token| HOW.contains(&token.text.as_str()))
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
            spelling,
        }
    }

    /// The phrase for `text`, of which `read` are the words and whose last word may go on. `before` is the number of
    /// phrases before it.
    ///
    /// `can't` is one word, but `an't` may become `an'table`, which is two. So both are looked for. Next to other words
    /// of one phrase there is no way to say that. There it is `an` as the beginning of a word, as it was before the
    /// last key, which finds both.
    fn unfinished(read: &Read, text: &str, spelling: Spelling, before: usize) -> (Self, Role) {
        let is_alone = read.tokens.len() == 1;
        let stem = before_negation(text);
        let shorter = stem.filter(|_| !is_alone);
        let shorter = shorter.and_then(|text| Read::new(text, read.tokens.len()));
        let mut phrase = Self::new(shorter.as_ref().unwrap_or(read), spelling);
        let role = phrase.extend_last_word(before);
        if let Some(word) = stem.filter(|_| is_alone) {
            phrase.or_two_words(word);
        }
        (phrase, role)
    }

    /// Lets this phrase, a single word, also be `word` and one after it that begins with `t`.
    fn or_two_words(&mut self, word: &str) {
        let tokens = groups(word).chain(groups("t"));
        let tokens: Vec<Token> = tokens.flat_map(|group| group.tokens).collect();
        let mut two = steps(&tokens, self.spelling);
        if let Some(last) = two.last_mut() {
            last.extend(self.spelling);
        }
        self.joined = self.steps.pop();
        self.steps = two;
    }

    /// Lets the last word match longer words too, and says what the phrase is then. `before` is the
    /// number of phrases before it.
    fn extend_last_word(&mut self, before: usize) -> Role {
        if let Some(joined) = &mut self.joined {
            joined.extend(self.spelling);
        }
        let is_alone = self.steps.len() == 1;
        let Some(last) = self.steps.last_mut() else {
            return Role::Content;
        };
        let is_letter = last.only_character().is_some_and(char::is_alphabetic);
        if is_letter && !is_alone {
            self.steps.pop();
            return Role::Content;
        }
        last.extend(self.spelling);
        if is_letter && before > 0 {
            Role::Letter
        } else {
            Role::Content
        }
    }
}

impl Step {
    /// The typed word, if it has one character only.
    fn only_character(&self) -> Option<char> {
        let Some(Operand::Whole(Lexeme::Exact(text))) = self.operands.first() else {
            return None;
        };
        only_char(text)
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
    // What is left of a word may be a word by itself, and other words may have the same left.
    if spelling == Spelling::AnyInflection
        && let Some(kin) = kin(word)
    {
        for lexeme in [Lexeme::Exact(kin.clone()), Lexeme::Kin(kin)] {
            if !lexemes.contains(&lexeme) {
                lexemes.push(lexeme);
            }
        }
    }
    lexemes.into_iter().map(Operand::Whole).collect()
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
