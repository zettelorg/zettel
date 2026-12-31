//! What several tests need.

use proptest::prelude::*;
use zettel_meaning::{OfText, Piece, cut};
use zettel_text::{Block, BlockKind};

/// A page body, as the tests write it down: a line that begins with `# ` is a heading.
pub(crate) fn body<'a>(text: &'a str) -> Vec<Block<'a>> {
    let lines = text.lines();
    let block = |line: &'a str| {
        let (kind, text) = match line.strip_prefix("# ") {
            Some(heading) => (BlockKind::Heading, heading),
            None => (BlockKind::Text, line),
        };
        Block { kind, text }
    };
    lines.map(block).collect()
}

pub(crate) fn pieces<'a>(title: &'a str, blocks: &[Block<'a>]) -> Vec<Piece<'a, OfText>> {
    cut(title, blocks.iter().copied()).collect()
}

/// Lines of every kind: words, long ones without a space, other scripts, emoji of several characters, white space,
/// and whatever else there is.
pub(crate) fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "([a-z]{1,9}[ .,] ?){0,80}",
        1 => "[a-z0-9]{800,2500}",
        1 => "[東京大阪会議。、]{0,1200}",
        1 => "(👩‍👩‍👧|🇩🇪|e\u{301}|กำ| ){0,500}",
        1 => "[ \t\u{a0}]{0,5}",
        2 => "\\PC{0,60}",
    ]
}

/// A section: its heading and its lines.
pub(crate) fn section() -> impl Strategy<Value = (String, Vec<String>)> {
    let heading = prop_oneof![
        5 => "[A-Z][a-z]{0,20}",
        1 => "[a-z ]{0,600}",
        1 => Just(String::new()),
    ];
    (heading, prop::collection::vec(line(), 0..8))
}

pub(crate) fn blocks(sections: &[(String, Vec<String>)]) -> Vec<Block<'_>> {
    let blocks = sections.iter().flat_map(|(heading, lines)| {
        let lines = lines.iter().map(|text| (BlockKind::Text, text));
        [(BlockKind::Heading, heading)].into_iter().chain(lines)
    });
    blocks.map(|(kind, text)| Block { kind, text }).collect()
}
