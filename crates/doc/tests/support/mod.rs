//! Stands in for Postgres: a strict reader and matcher for the literals the analyzer writes.
//!
//! The reader accepts only the subset of the syntax the crate uses, and panics on anything else.

use std::collections::BTreeMap;

use zettel_doc::search::{
    Block, BlockKind, LastWord, ParsedQuery, SearchIn, SearchQuery, index_page, parse_query,
};

/// A `tsvector`: lexemes with their positions.
#[derive(Debug)]
pub(crate) struct Vector(BTreeMap<String, Vec<u16>>);

/// A `tsquery`: phrases that must all match, or not match.
#[derive(Debug)]
pub(crate) struct Query(Vec<Condition>);

#[derive(Debug)]
struct Condition {
    is_excluded: bool,
    first: Vec<Operand>,
    rest: Vec<(u16, Vec<Operand>)>,
}

#[derive(Debug)]
struct Operand {
    lexeme: String,
    is_prefix: bool,
}

struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn eat(&mut self, token: &str) -> bool {
        let rest = self.0.strip_prefix(token);
        self.0 = rest.unwrap_or(self.0);
        rest.is_some()
    }

    fn expect(&mut self, token: &str) {
        assert!(self.eat(token), "expected {token:?} at {:?}", self.0);
    }

    fn quoted(&mut self) -> String {
        self.expect("'");
        let end = self.0.find(['\'', '\\']).expect("a closing quote");
        let lexeme = self.0[..end].to_owned();
        self.0 = &self.0[end..];
        self.expect("'");
        assert!(!lexeme.is_empty(), "an empty lexeme");
        assert!(lexeme.len() <= 2046, "a lexeme of {} bytes", lexeme.len());
        assert!(!lexeme.contains('\0'), "a NUL byte");
        lexeme
    }

    fn number(&mut self) -> u16 {
        let end = self
            .0
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(self.0.len());
        let number = self.0[..end].parse().expect("a number");
        self.0 = &self.0[end..];
        number
    }

    fn operand(&mut self) -> Operand {
        Operand {
            lexeme: self.quoted(),
            is_prefix: self.eat(":*"),
        }
    }

    fn step(&mut self) -> Vec<Operand> {
        if !self.eat("(") {
            return vec![self.operand()];
        }
        let mut operands = vec![self.operand()];
        while self.eat(" | ") {
            operands.push(self.operand());
        }
        self.expect(")");
        operands
    }

    fn condition(&mut self) -> Condition {
        let is_excluded = self.eat("!");
        self.expect("(");
        let first = self.step();
        let mut rest = Vec::new();
        while self.eat(" <") {
            let distance = self.number();
            self.expect("> ");
            rest.push((distance, self.step()));
        }
        self.expect(")");
        Condition {
            is_excluded,
            first,
            rest,
        }
    }
}

impl Vector {
    pub(crate) fn parse(literal: &str) -> Self {
        let mut reader = Reader(literal);
        let mut lexemes = BTreeMap::new();
        let mut bytes = 0;
        while !reader.0.is_empty() {
            assert!(lexemes.is_empty() || reader.eat(" "));
            let lexeme = reader.quoted();
            reader.expect(":");
            let mut positions = Vec::new();
            loop {
                positions.push(reader.number());
                let _ = reader.eat("A") || reader.eat("B");
                if !reader.eat(",") {
                    break;
                }
            }
            assert!(
                positions.is_sorted_by(|a, b| a < b),
                "{lexeme}: {positions:?}"
            );
            assert!(positions.iter().all(|p| (1..=16_383).contains(p)));
            assert!(positions.len() <= 256);
            bytes += lexeme.len().next_multiple_of(2) + 2 + 2 * positions.len();
            assert!(
                lexemes.insert(lexeme, positions).is_none(),
                "a repeated lexeme"
            );
        }
        assert!(bytes < 1 << 20, "{bytes} bytes");
        Self(lexemes)
    }

    fn positions(&self, operands: &[Operand]) -> Vec<u16> {
        let found = |operand: &Operand| -> Vec<u16> {
            self.0
                .iter()
                .filter(|(lexeme, _)| {
                    **lexeme == operand.lexeme
                        || (operand.is_prefix && lexeme.starts_with(&operand.lexeme))
                })
                .flat_map(|(_, positions)| positions.clone())
                .collect()
        };
        operands.iter().flat_map(found).collect()
    }
}

impl Query {
    pub(crate) fn parse(literal: &str) -> Self {
        let mut reader = Reader(literal);
        let mut conditions = vec![reader.condition()];
        while reader.eat(" & ") {
            conditions.push(reader.condition());
        }
        assert_eq!(reader.0, "");
        assert!(!conditions[0].is_excluded, "a query must require something");
        Self(conditions)
    }

    pub(crate) fn matches(&self, vector: &Vector) -> bool {
        self.0.iter().all(|condition| {
            let mut ends = vector.positions(&condition.first);
            for (distance, step) in &condition.rest {
                let next = vector.positions(step);
                ends = ends
                    .into_iter()
                    .map(|end| end + distance)
                    .filter(|end| next.contains(end))
                    .collect();
            }
            ends.is_empty() == condition.is_excluded
        })
    }
}

/// The vector of a page titled "A title".
pub(crate) fn vector(text: &str) -> Vector {
    let block = Block {
        kind: BlockKind::Text,
        text,
    };
    Vector::parse(index_page("A title", [block]).tsvector.as_str())
}

pub(crate) fn search(input: &str, last_word: LastWord) -> Option<SearchQuery> {
    match parse_query(input, last_word) {
        ParsedQuery::Search(query) => Some(query),
        ParsedQuery::Nothing(_) => None,
    }
}

/// Whether searching for `input` finds a page with this text.
pub(crate) fn finds(input: &str, last_word: LastWord, text: &str) -> bool {
    let query = search(input, last_word).expect("a query");
    Query::parse(query.to_tsquery(SearchIn::WholePage).as_str()).matches(&vector(text))
}
