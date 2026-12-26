//! What several unit tests need.

use super::query::{Operand, Phrase, Step};
use super::{Block, BlockKind, LastWord, ParsedQuery, SearchQuery, parse_query};

pub(super) fn query(input: &str, last_word: LastWord) -> SearchQuery {
    match parse_query(input, last_word) {
        ParsedQuery::Search(query) => query,
        ParsedQuery::Nothing(reason) => panic!("{input}: {reason:?}"),
    }
}

pub(super) fn block(text: &str) -> Block<'_> {
    Block {
        kind: BlockKind::Text,
        text,
    }
}

/// The query as a formula: `|` between what may stand for a word, `*` after a beginning, `<n>`
/// between words at a distance, `!` before an exclusion.
pub(super) fn show(query: &SearchQuery) -> String {
    let required = query.required.iter().map(show_phrase);
    let excluded = query.excluded.iter().map(show_phrase);
    let excluded = excluded.map(|phrase| format!("!{phrase}"));
    required.chain(excluded).collect::<Vec<_>>().join(" & ")
}

fn show_phrase(phrase: &Phrase) -> String {
    let mut sequence = String::new();
    let mut last = None;
    for step in &phrase.steps {
        if let Some(last) = last {
            sequence.push_str(&format!(" <{}> ", step.offset - last));
        }
        sequence.push_str(&show_step(step));
        last = Some(step.offset);
    }
    match &phrase.joined {
        Some(joined) => format!("({} | ({sequence}))", show_step(joined)),
        None => format!("({sequence})"),
    }
}

fn show_step(step: &Step) -> String {
    let operands: Vec<_> = step
        .operands
        .iter()
        .map(|operand| match operand {
            Operand::Whole(lexeme) => lexeme.stored(),
            Operand::Prefix(lexeme) => format!("{}*", lexeme.stored()),
        })
        .collect();
    match operands.as_slice() {
        [operand] => operand.clone(),
        operands => format!("({})", operands.join(" | ")),
    }
}
