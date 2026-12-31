//! A query as separate terms, each of which can be weighed, spelled otherwise or left out.

use super::clause::Spelling;
use super::lexeme::Lexeme;
use super::query::{Operand, Phrase, SearchQuery, Step};

/// How a word is meant to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WordEnd {
    /// As it stands.
    Whole,
    /// It may go on, because it is still being typed.
    Open,
}

/// A word to look for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pattern {
    /// Folded.
    pub text: String,
    pub end: WordEnd,
}

/// A word of a sequence.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PhraseWord {
    /// How many words after the first one it comes.
    pub offset: usize,
    pub pattern: Pattern,
}

/// One thing that somebody typed: a word, a compound such as `wi-fi`, or something in quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryTerm {
    /// In order. Never empty, and more than one for a compound, a quoted phrase, and three or more
    /// characters of a script without spaces.
    pub words: Vec<PhraseWord>,
    /// A compound in one word, which means the same.
    pub joined: Option<Pattern>,
    pub quoting: Quoting,
    pub need: Need,
}

/// Whether a page has to have a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Need {
    Required,
    /// It is a common word such as `from`, or the first letter of the next word. A page that has it
    /// too, and in its place, is a better answer.
    Optional,
}

/// Whether a term means more than what is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Quoting {
    /// Other forms of its words are welcome.
    Plain,
    /// It was in quotes, or it is an exclusion. It means exactly what was typed.
    Quoted,
}

impl QueryTerm {
    /// The word this term consists of, if it is a single one.
    #[must_use]
    pub fn single(&self) -> Option<&Pattern> {
        match self.words.as_slice() {
            [word] => Some(&word.pattern),
            _ => None,
        }
    }
}

impl SearchQuery {
    /// What was asked for, in the order it was typed. At least one term is required.
    #[must_use]
    pub fn terms(&self) -> Vec<QueryTerm> {
        let mut terms = Vec::new();
        let mut optional = self.optional.iter().peekable();
        for before in 0..=self.required.len() {
            while let Some((_, phrase)) = optional.next_if(|(place, _)| *place == before) {
                terms.push(term(phrase, Need::Optional));
            }
            let required = self.required.get(before);
            terms.extend(required.map(|phrase| term(phrase, Need::Required)));
        }
        terms
    }

    /// What it must not have. An exclusion of several words excludes only that sequence.
    #[must_use]
    pub fn excluded(&self) -> Vec<QueryTerm> {
        self.excluded
            .iter()
            .map(|phrase| term(phrase, Need::Required))
            .collect()
    }
}

fn term(phrase: &Phrase, need: Need) -> QueryTerm {
    let words = phrase.steps.iter().filter_map(|step| {
        Some(PhraseWord {
            offset: step.offset,
            pattern: typed(step)?,
        })
    });
    QueryTerm {
        words: words.collect(),
        joined: phrase.joined.as_ref().and_then(typed),
        quoting: match phrase.spelling {
            Spelling::AnyInflection => Quoting::Plain,
            Spelling::AsTyped => Quoting::Quoted,
        },
        need,
    }
}

/// The word itself, which is always the first operand of a step.
fn typed(step: &Step) -> Option<Pattern> {
    let (lexeme, end) = match step.operands.first()? {
        Operand::Whole(lexeme) => (lexeme, WordEnd::Whole),
        Operand::Prefix(lexeme) => (lexeme, WordEnd::Open),
    };
    match lexeme {
        Lexeme::Exact(text) => Some(Pattern {
            text: text.clone(),
            end,
        }),
        Lexeme::Part(_)
        | Lexeme::Form(_)
        | Lexeme::Stem(_)
        | Lexeme::Kin(_)
        | Lexeme::Initials(_)
        | Lexeme::Option(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LastWord;
    use crate::testing::query;

    /// `word`, `begin*` or `two+words`, with the compound in square brackets, quotes around what is
    /// quoted, and round brackets around what is optional.
    fn show(term: &QueryTerm) -> String {
        let pattern = |pattern: &Pattern| match pattern.end {
            WordEnd::Whole => pattern.text.clone(),
            WordEnd::Open => format!("{}*", pattern.text),
        };
        let mut out = String::new();
        let mut last = 0;
        for word in &term.words {
            out.push_str(&"+".repeat(word.offset - last));
            out.push_str(&pattern(&word.pattern));
            last = word.offset;
        }
        if let Some(joined) = &term.joined {
            out.push_str(&format!("[{}]", pattern(joined)));
        }
        match (term.quoting, term.need) {
            (Quoting::Plain, Need::Required) => out,
            (Quoting::Plain, Need::Optional) => format!("({out})"),
            (Quoting::Quoted, _) => format!("\"{out}\""),
        }
    }

    fn terms(input: &str) -> Vec<String> {
        let query = query(input, LastWord::InProgress);
        query.terms().iter().map(show).collect()
    }

    #[test]
    fn each_word_is_a_term() {
        assert_eq!(terms("Restore backu"), ["restore", "backu*"]);
        assert_eq!(terms("Milestone 5"), ["milestone", "5*"]);
        assert_eq!(terms("Milestone 5 "), ["milestone", "5"]);
        assert_eq!(terms("restored "), ["restored"]);
    }

    #[test]
    fn common_words_and_first_letters_are_optional() {
        assert_eq!(terms("How to restore"), ["(how)", "(to)", "restore*"]);
        assert_eq!(terms("letters from dad "), ["letters", "(from)", "dad"]);
        assert_eq!(terms("plan b"), ["plan", "(b*)"]);
        assert_eq!(terms("to do "), ["to", "do"]);
        assert_eq!(terms("to d"), ["to", "(d*)"]);
        assert_eq!(terms("d"), ["d*"]);
    }

    #[test]
    fn what_belongs_together_is_one_term() {
        assert_eq!(terms("wi-fi router "), ["wi+fi[wifi]", "router"]);
        assert_eq!(terms("10.0.12"), ["10+0+12*[10.0.12*]"]);
        assert_eq!(terms("18,000 "), ["18+000"]);
        assert_eq!(terms("東京都 "), ["東京+京都"]);
        assert_eq!(terms("\"東京都 tower\""), ["\"東京+京都++tower\""]);
    }

    #[test]
    fn quoted_terms_say_so() {
        assert_eq!(
            terms("\"running\" \"Save ack"),
            ["\"running\"", "\"save+ack*\""]
        );
    }

    #[test]
    fn exclusions_keep_their_sequence() {
        let query = query(
            "coffee -java -\"espresso machine\" -wi-fi",
            LastWord::InProgress,
        );
        let excluded: Vec<_> = query.excluded().iter().map(show).collect();
        assert_eq!(excluded, ["\"java\"", "\"espresso+machine\"", "\"wi+fi\""]);
        assert_eq!(query.terms().len(), 1);
    }
}
