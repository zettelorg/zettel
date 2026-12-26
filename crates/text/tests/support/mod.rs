//! Stands in for Postgres: a strict reader and matcher for the literals the analyzer writes.
//!
//! The reader accepts only the subset of the syntax the crate uses, and panics on anything else.

use std::collections::BTreeMap;

use zettel_text::{
    Block, BlockKind, Candidate, Confirmation, LastWord, LimitedPages, ParsedQuery, SearchIn,
    SearchQuery, SnippetWidth, parse_query,
};

/// A `tsvector`: lexemes with their positions.
#[derive(Debug)]
pub(crate) struct Vector(pub(crate) BTreeMap<String, Vec<u16>>);

/// A `tsquery`.
#[derive(Debug)]
pub(crate) enum Query {
    Word {
        lexeme: String,
        is_prefix: bool,
    },
    Not(Box<Query>),
    And(Vec<Query>),
    Or(Vec<Query>),
    /// The first operand, then the others with their distance from the one before.
    Sequence(Box<Query>, Vec<(u16, Query)>),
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

    fn any(&mut self) -> Query {
        self.list(" | ", Self::all, Query::Or)
    }

    fn all(&mut self) -> Query {
        self.list(" & ", Self::sequence, Query::And)
    }

    fn list(
        &mut self,
        separator: &str,
        item: fn(&mut Self) -> Query,
        make: fn(Vec<Query>) -> Query,
    ) -> Query {
        let mut items = vec![item(self)];
        while self.eat(separator) {
            items.push(item(self));
        }
        if items.len() > 1 {
            make(items)
        } else {
            items.remove(0)
        }
    }

    fn sequence(&mut self) -> Query {
        let first = self.operand();
        let mut rest = Vec::new();
        while self.eat(" <") {
            let distance = self.number();
            self.expect("> ");
            rest.push((distance, self.operand()));
        }
        if rest.is_empty() {
            return first;
        }
        Query::Sequence(Box::new(first), rest)
    }

    fn operand(&mut self) -> Query {
        if self.eat("!") {
            return Query::Not(Box::new(self.operand()));
        }
        if self.eat("(") {
            let query = self.any();
            self.expect(")");
            return query;
        }
        Query::Word {
            lexeme: self.quoted(),
            is_prefix: self.eat(":*"),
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

    fn positions(&self, word: &str, is_prefix: bool) -> Vec<u16> {
        self.0
            .iter()
            .filter(|(lexeme, _)| *lexeme == word || (is_prefix && lexeme.starts_with(word)))
            .flat_map(|(_, positions)| positions.clone())
            .collect()
    }
}

impl Query {
    pub(crate) fn parse(literal: &str) -> Self {
        let mut reader = Reader(literal);
        let query = reader.any();
        assert_eq!(reader.0, "");
        query
    }

    pub(crate) fn matches(&self, vector: &Vector) -> bool {
        match self {
            Self::Not(query) => !query.matches(vector),
            Self::And(queries) => queries.iter().all(|query| query.matches(vector)),
            Self::Or(queries) => queries.iter().any(|query| query.matches(vector)),
            Self::Word { .. } | Self::Sequence(..) => !self.ends(vector).is_empty(),
        }
    }

    /// The positions where a word or sequence ends.
    fn ends(&self, vector: &Vector) -> Vec<u16> {
        match self {
            Self::Word { lexeme, is_prefix } => vector.positions(lexeme, *is_prefix),
            Self::Or(queries) => queries
                .iter()
                .flat_map(|query| query.ends(vector))
                .collect(),
            Self::Sequence(first, rest) => {
                let mut ends = first.ends(vector);
                for (distance, step) in rest {
                    let next = step.ends(vector);
                    ends.retain_mut(|end| {
                        *end += distance;
                        next.contains(end)
                    });
                }
                ends
            }
            Self::Not(_) | Self::And(_) => panic!("not in a sequence"),
        }
    }
}

pub(crate) fn block(text: &str) -> Block<'_> {
    Block {
        kind: BlockKind::Text,
        text,
    }
}

pub(crate) fn search(input: &str, last_word: LastWord) -> Option<SearchQuery> {
    match parse_query(input, last_word) {
        ParsedQuery::Search(query) => Some(query),
        ParsedQuery::Nothing(_) => None,
    }
}

pub(crate) fn strictly(query: &SearchQuery, page: &Vector) -> bool {
    Query::parse(query.to_tsquery(SearchIn::WholePage).as_str()).matches(page)
}

/// Whether the page is a candidate, or found by a query that needs none.
pub(crate) fn relaxedly(query: &SearchQuery, page: &Vector) -> bool {
    match query.limited_pages() {
        LimitedPages::Check(search) => Query::parse(search.tsquery().as_str()).matches(page),
        LimitedPages::Strict => strictly(query, page),
    }
}

/// Whether reading a page titled "A title" confirms it. `None` if the query needs no confirming.
pub(crate) fn confirms(query: &SearchQuery, text: &str) -> Option<bool> {
    let LimitedPages::Check(mut search) = query.limited_pages() else {
        return None;
    };
    let width = SnippetWidth::default();
    match search.confirm(Candidate::new(()), "A title", &[block(text)], width) {
        Confirmation::Confirmed(_) => Some(true),
        Confirmation::Rejected => Some(false),
        Confirmation::Unchecked(_) => panic!("a page beyond the limit"),
    }
}
