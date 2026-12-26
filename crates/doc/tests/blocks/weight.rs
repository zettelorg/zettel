//! What blocks are said to take, against the documents that they become.

use zettel_api::{Block, BlockContent, CellKind, CellSpan, Inline, Mark, TableCell, TableRow};
use zettel_doc::blocks::{seed, weigh, weigh_json};
use zettel_doc::engine::weigh_document;

fn text(text: &str, marks: Vec<Mark>) -> Inline {
    let text = text.to_owned();
    Inline::Text { text, marks }
}

fn paragraph(text: Vec<Inline>) -> Block {
    Block::new(BlockContent::Paragraph { text })
}

fn table() -> Block {
    let cell = || TableCell {
        kind: CellKind::Data,
        columns: CellSpan::try_from(1).unwrap(),
        rows: CellSpan::try_from(1).unwrap(),
        text: Vec::new(),
    };
    let row = || TableRow {
        cells: (0..20).map(|_| cell()).collect(),
    };
    let rows = (0..20).map(|_| row()).collect();
    Block::new(BlockContent::Table { rows })
}

/// Whatever is on a page: the bounds are there for the kinds that take the most for each byte.
#[test]
fn blocks_weigh_what_their_document_does() {
    let bold = |it: usize| {
        text(
            "a",
            if it.is_multiple_of(2) {
                vec![]
            } else {
                vec![Mark::Bold]
            },
        )
    };
    let kinds = [
        ("empty", vec![paragraph(vec![]); 500]),
        ("dividers", vec![Block::new(BlockContent::Divider); 500]),
        ("short", vec![paragraph(vec![text("a", vec![])]); 500]),
        (
            "sentences",
            vec![paragraph(vec![text(&"word ".repeat(15), vec![])]); 500],
        ),
        (
            "bold letters",
            vec![paragraph((0..1_000).map(bold).collect())],
        ),
        (
            "line breaks",
            vec![paragraph(vec![Inline::LineBreak; 1_000])],
        ),
        ("tables", vec![table(); 5]),
        (
            "one long text",
            vec![paragraph(vec![text(&"x".repeat(1 << 20), vec![])])],
        ),
    ];
    for (kind, blocks) in kinds {
        let document = weigh_document(seed(&blocks).unwrap().as_bytes()).unwrap();
        let json = serde_json::to_string(&blocks).unwrap();
        for (what, said, most) in [
            ("blocks", weigh(&blocks), 3),
            ("JSON", weigh_json(&json), 4),
        ] {
            println!("{kind}: {what} {said}, document {document}");
            // An empty document has some KiB that do not count here.
            assert!(
                said + (8 << 10) >= document,
                "{kind}: {what} {said} of {document}"
            );
            assert!(
                said <= most * document,
                "{kind}: {what} {said} of {document}"
            );
        }
    }
}

/// Nobody makes a page heavier by writing about JSON.
#[test]
fn words_that_look_like_json_are_letters() {
    let blocks = [paragraph(vec![text(
        &r#""type": "content": "kind":"#.repeat(100),
        vec![],
    )])];
    let json = serde_json::to_string(&blocks).unwrap();
    assert!(weigh_json(&json) < 10_000 + json.len());
}
