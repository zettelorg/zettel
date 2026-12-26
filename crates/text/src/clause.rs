//! Splitting what a user typed at spaces, quotes and dashes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Polarity {
    Required,
    Excluded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spelling {
    AnyInflection,
    AsTyped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Boundary {
    /// Something follows the clause, or its quote was closed.
    Closed,
    /// The input ends within the clause.
    Open,
}

/// A stretch of input between spaces or between quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Clause<'a> {
    pub(super) text: &'a str,
    pub(super) polarity: Polarity,
    pub(super) spelling: Spelling,
    pub(super) boundary: Boundary,
}

impl Clause<'_> {
    /// How the clause's words are matched. An exclusion hides pages, so it never reaches beyond
    /// what was typed.
    pub(super) fn wanted_spelling(&self) -> Spelling {
        match self.polarity {
            Polarity::Required => self.spelling,
            Polarity::Excluded => Spelling::AsTyped,
        }
    }
}

#[derive(Debug)]
pub(super) struct Clauses<'a> {
    rest: &'a str,
}

impl<'a> Clauses<'a> {
    pub(super) fn new(input: &'a str) -> Self {
        Self { rest: input }
    }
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
