//! Writing a query as a `tsquery`.

use std::fmt;

use super::lexeme::push_quoted;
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
}

fn render_phrase(phrase: &Phrase, search_in: SearchIn) -> String {
    let mut out = String::new();
    let mut previous = None;
    for step in &phrase.steps {
        if let Some(previous) = previous {
            let distance = step.offset - previous;
            out.push_str(&format!(" <{distance}> "));
        }
        out.push_str(&render_step(step, search_in));
        previous = Some(step.offset);
    }
    out
}

fn render_step(step: &Step, search_in: SearchIn) -> String {
    let operands: Vec<String> = step
        .operands
        .iter()
        .map(|operand| render_operand(operand, search_in))
        .collect();
    match operands.as_slice() {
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
