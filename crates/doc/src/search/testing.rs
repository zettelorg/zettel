//! What several unit tests need.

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
