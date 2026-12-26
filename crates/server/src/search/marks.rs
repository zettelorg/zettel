//! What is marked in the titles and texts of results.
//!
//! The analyzer marks what a query asks for. A page may have been found by something else that stands for it:
//! another spelling, a date written in another way, the parts of a compound. So this writes a query with all of it.

use zettel_find::{Form, Stage, Step, Typing, WordEnd};
use zettel_text::{
    Block, Emphasis, LastWord, ParsedQuery, SearchQuery, Segment, Snippet, SnippetWidth,
    build_snippet, highlight_title, parse_query,
};

use super::judge::words_of;

/// What to mark, if anything.
#[derive(Debug)]
pub(super) struct Marks {
    in_titles: Option<SearchQuery>,
    in_texts: Option<SearchQuery>,
}

impl Marks {
    /// For a list that nobody asked for with words.
    pub(super) fn none() -> Self {
        Self {
            in_titles: None,
            in_texts: None,
        }
    }

    /// For the pages of a step of the search for `text`.
    pub(super) fn of_step(step: &Step, text: &str, typing: Typing) -> Self {
        let last = match typing {
            Typing::InProgress => LastWord::InProgress,
            Typing::Finished => LastWord::Complete,
        };
        let typed = || query(text, last);
        let meant = everything(step);
        match step.stage {
            // The text is the title, in sequence. In the text of the page its words are looked for one by one.
            Stage::Title | Stage::InTitle => Self {
                in_titles: meant,
                in_texts: typed(),
            },
            Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::Respelled
            | Stage::OneDropped
            | Stage::TwoDropped
            | Stage::Rarest => Self {
                in_titles: meant.clone(),
                in_texts: meant,
            },
        }
    }

    /// A title in parts.
    pub(super) fn title(&self, title: &str) -> Vec<Segment> {
        match &self.in_titles {
            Some(query) => highlight_title(title, query),
            None if title.is_empty() => Vec::new(),
            None => vec![Segment {
                text: title.to_owned(),
                emphasis: Emphasis::Plain,
            }],
        }
    }

    /// The part of a text that has most of what is marked. `None` if nothing is.
    pub(super) fn snippet(&self, text: &[Block<'_>]) -> Option<Snippet> {
        let snippet = build_snippet(text, self.in_texts.as_ref()?, SnippetWidth::default());
        let is_marked = |segment: &Segment| segment.emphasis == Emphasis::Highlighted;
        snippet.segments.iter().any(is_marked).then_some(snippet)
    }
}

fn query(text: &str, last: LastWord) -> Option<SearchQuery> {
    match parse_query(text, last) {
        ParsedQuery::Search(query) => Some(query),
        ParsedQuery::Nothing(_) => None,
    }
}

/// A query for everything that stands for something in the terms of a step.
fn everything(step: &Step) -> Option<SearchQuery> {
    let mut whole: Vec<String> = Vec::new();
    // Only the last word of a query can be the beginning of a longer one.
    let mut open: Option<String> = None;
    for term in &step.terms.terms {
        if let Some(typed) = &term.typed {
            match typed.end {
                WordEnd::Open => open = Some(typed.text.clone()),
                WordEnd::Whole => whole.push(typed.text.clone()),
            }
        }
        for alternative in &term.alternatives {
            whole.extend(clause(&alternative.form));
        }
    }
    let last = if open.is_some() {
        LastWord::InProgress
    } else {
        LastWord::Complete
    };
    let mut clauses: Vec<String> = Vec::new();
    for clause in whole.into_iter().filter(|it| Some(it) != open.as_ref()) {
        if !clauses.contains(&clause) {
            clauses.push(clause);
        }
    }
    clauses.extend(open);
    query(&clauses.join(" "), last)
}

/// A form in the language of queries.
fn clause(form: &Form) -> Vec<String> {
    let words = words_of(form);
    match form {
        // The typed word finds its other forms by itself.
        Form::Stem(_) => Vec::new(),
        Form::Word(_) | Form::All(_) => words.into_iter().map(str::to_owned).collect(),
        Form::Phrase(_) => vec![format!("\"{}\"", words.join(" "))],
    }
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
