//! Writing a query as a `tsquery`.

use std::fmt;

use super::lexeme::{push_quoted, volume_prefix};
use super::query::{Operand, Phrase, SearchQuery, Step};

/// Which part of a page must match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchIn {
    WholePage,
    /// Titles only, for required and excluded words alike.
    Titles,
}

/// The text form of a `tsquery`. Bind it as `text` and cast it: `$1::text::tsquery`.
///
/// Valid by construction: only [`SearchQuery::to_tsquery`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TsQueryLiteral(String);

impl TsQueryLiteral {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Display for TsQueryLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl SearchQuery {
    /// The query, exact for every page whose [`Coverage`](super::Coverage) is `Full`.
    #[must_use]
    pub fn to_tsquery(&self, search_in: SearchIn) -> TsQueryLiteral {
        let required = self
            .required
            .iter()
            .map(|phrase| format!("({})", render_phrase(phrase, search_in)));
        let excluded = self
            .excluded
            .iter()
            .map(|phrase| format!("!({})", render_phrase(phrase, search_in)));
        TsQueryLiteral(required.chain(excluded).collect::<Vec<_>>().join(" & "))
    }

    /// The query without regard to the order of words, for whole pages whose coverage is not
    /// `Full`. It finds every such page that matches, and some that do not, so check each result
    /// with [`confirm_match`](super::confirm_match).
    ///
    /// `None` if the query asks for no sequence of words. Then [`Self::to_tsquery`] is exact for
    /// these pages too and nothing needs checking.
    #[must_use]
    pub fn to_relaxed_tsquery(&self) -> Option<TsQueryLiteral> {
        let mut phrases = self.required.iter().chain(&self.excluded);
        if phrases.all(|phrase| phrase.steps.len() == 1) {
            return None;
        }
        let required = self
            .required
            .iter()
            .map(|phrase| format!("({})", render_words(phrase)));
        // Whether a page contains an excluded sequence is not known until it is checked.
        let excluded = self
            .excluded
            .iter()
            .filter(|phrase| phrase.steps.len() == 1)
            .map(|phrase| format!("!({})", render_words(phrase)));
        let conditions: Vec<String> = required.chain(excluded).collect();
        Some(TsQueryLiteral(conditions.join(" & ")))
    }
}

/// The phrase as a sequence, or as one word if it is a compound.
fn render_phrase(phrase: &Phrase, search_in: SearchIn) -> String {
    let is_sequence = phrase.steps.len() > 1;
    let mut sequence = String::new();
    let mut previous = None;
    for step in &phrase.steps {
        if let Some(previous) = previous {
            let distance = step.offset - previous;
            sequence.push_str(&format!(" <{distance}> "));
        }
        let mut operands = render_operands(step, search_in);
        if is_sequence {
            operands.extend(step.operands.iter().filter_map(|operand| {
                further_positions(operand).map(|prefix| render_operand(&prefix, search_in))
            }));
        }
        sequence.push_str(&any_of(&operands));
        previous = Some(step.offset);
    }
    or_joined(phrase, sequence, search_in)
}

/// All words of the phrase, or the phrase as one word if it is a compound.
fn render_words(phrase: &Phrase) -> String {
    let words: Vec<String> = phrase
        .steps
        .iter()
        .map(|step| any_of(&render_operands(step, SearchIn::WholePage)))
        .collect();
    or_joined(phrase, words.join(" & "), SearchIn::WholePage)
}

fn or_joined(phrase: &Phrase, steps: String, search_in: SearchIn) -> String {
    match &phrase.joined {
        Some(joined) => format!(
            "{} | ({steps})",
            any_of(&render_operands(joined, search_in))
        ),
        None => steps,
    }
}

/// Matches the positions of a lexeme beyond those that fit in it. Only sequences need them.
fn further_positions(operand: &Operand) -> Option<Operand> {
    match operand {
        Operand::Whole(lexeme) => Some(Operand::Prefix(volume_prefix(&lexeme.stored()))),
        // A prefix includes them.
        Operand::Prefix(_) => None,
    }
}

fn render_operands(step: &Step, search_in: SearchIn) -> Vec<String> {
    step.operands
        .iter()
        .map(|operand| render_operand(operand, search_in))
        .collect()
}

fn any_of(operands: &[String]) -> String {
    match operands {
        [operand] => operand.clone(),
        operands => format!("({})", operands.join(" | ")),
    }
}

fn render_operand(operand: &Operand, search_in: SearchIn) -> String {
    let mut out = String::new();
    let flags = match (operand, search_in) {
        (Operand::Whole(_), SearchIn::WholePage) => "",
        (Operand::Whole(_), SearchIn::Titles) => ":A",
        (Operand::Prefix(_), SearchIn::WholePage) => ":*",
        (Operand::Prefix(_), SearchIn::Titles) => ":*A",
    };
    match operand {
        Operand::Whole(lexeme) => push_quoted(&lexeme.stored(), &mut out),
        Operand::Prefix(prefix) => push_quoted(prefix, &mut out),
    }
    out.push_str(flags);
    out
}
