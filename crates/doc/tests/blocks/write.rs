//! From blocks to documents.

use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, CellSpan, Inline, LongLines, Mark, TableCell,
    TableRow,
};
use zettel_doc::blocks::{SeedError, WriteError, read, seed, seed_again, write};
use zettel_doc::engine::{AttrValue, ClientId, DocEngine, Element, Node, OctoEngine, Stored};
use zettel_doc::schema::{engine_config, text_holders};

use crate::support::{block, marked, page, paragraph, text, through_a_document, user_id};

const GOLDEN: &str = include_str!("../../../api/src/blocks_golden.json");

/// One block of every kind that can be written, with everything it can have.
fn every_kind() -> Vec<Block> {
    let mut blocks: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    blocks.retain(|block| !matches!(block.content, BlockContent::Unsupported { .. }));
    for block in &mut blocks {
        if let BlockContent::Paragraph { text } = &mut block.content
            && let Some(Inline::Text { marks, .. }) = text.first_mut()
        {
            marks.retain(|mark| !matches!(mark, Mark::Comment { .. }));
        }
    }
    blocks
}

fn unsupported() -> BlockContent {
    BlockContent::Unsupported {
        name: "canvas".to_owned(),
        text: "a".to_owned(),
    }
}

fn comment() -> Inline {
    let thread_id = crate::support::thread("t");
    marked("a", &[Mark::Comment { thread_id }])
}

fn elements(nodes: &[Node]) -> impl Iterator<Item = &Element> {
    nodes.iter().filter_map(|node| match node {
        Node::Element(element) => Some(element),
        Node::Text(_) | Node::Foreign => None,
    })
}

#[test]
fn every_kind_comes_back_as_it_was() {
    let blocks = every_kind();
    let mut read = through_a_document(&blocks);
    assert!(read[1].id.is_some(), "a block without an id gets one");
    read[1].id = None;
    assert_eq!(read, blocks);
}

/// Without a text there, two people who begin to type at once each make one, and the editor joins
/// the two badly.
#[test]
fn every_place_for_text_has_one_even_when_empty() {
    fn check(nodes: &[Node], checked: &mut usize) {
        for element in elements(nodes) {
            let has_text = |node: &Node| matches!(node, Node::Text(_));
            if text_holders().contains(&element.name.as_str()) {
                assert!(element.children.iter().any(has_text), "{element:?}");
                *checked += 1;
            }
            check(&element.children, checked);
        }
    }

    let mention = Inline::Mention {
        id: None,
        user_id: user_id(),
    };
    let cell = |kind| TableCell {
        kind,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text: Vec::new(),
    };
    let row = TableRow {
        cells: vec![cell(CellKind::Header), cell(CellKind::Data)],
    };
    let blocks = [
        BlockContent::Paragraph { text: Vec::new() },
        BlockContent::Toggle {
            text: vec![mention],
        },
        BlockContent::Code {
            language: None,
            long_lines: LongLines::default(),
            text: String::new(),
        },
        BlockContent::Table { rows: vec![row] },
    ]
    .map(Block::new);
    let tree = page(write(&blocks).unwrap()).tree().unwrap();
    let mut checked = 0;
    check(&tree.children, &mut checked);
    assert_eq!(checked, 5);
}

#[test]
fn defaults_are_left_out_and_values_have_their_types() {
    let plain = [
        block("a", 0, paragraph("a")),
        block("b", 0, BlockContent::Divider),
        block(
            "c",
            0,
            serde_json::from_str(r#"{"type":"todo","state":"open","text":[]}"#).unwrap(),
        ),
    ];
    for node in elements(&write(&plain).unwrap()) {
        let names: Vec<_> = node.attributes.keys().map(String::as_str).collect();
        assert!(names == ["id"] || names == ["id", "kind"], "{names:?}");
    }

    let nodes = write(&every_kind()).unwrap();
    let values = |name: &str| -> Vec<AttrValue> {
        elements(&nodes)
            .filter_map(|element| element.attributes.get(name).cloned())
            .collect()
    };
    assert_eq!(values("level"), [1.into()]);
    assert_eq!(values("checked"), [true.into()]);
    assert_eq!(values("start"), [4.into()]);
    assert_eq!(values("indent"), [1.into(), 1.into(), 2.into()]);
    assert_eq!(values("width"), [50.into()]);
    assert_eq!(values("view"), ["html".into()]);
    assert_eq!(values("height"), [240.into()]);
    assert_eq!(values("color"), ["amber".into()]);
}

#[test]
fn an_indent_that_is_too_large_is_not_written() {
    let blocks = [
        block("a", 5, paragraph("a")),
        block("b", 5, paragraph("b")),
        block("c", 0, paragraph("c")),
    ];
    let nodes = write(&blocks).unwrap();
    let indents: Vec<_> = elements(&nodes)
        .map(|element| element.attributes.get("indent").cloned())
        .collect();
    assert_eq!(indents, [None, Some(1.into()), None]);
}

#[test]
fn an_id_is_used_once() {
    let twice = [block("a", 0, paragraph("1")), block("a", 0, paragraph("2"))];
    let ids: Vec<_> = through_a_document(&twice)
        .into_iter()
        .map(|block| block.id.unwrap())
        .collect();
    assert_eq!(ids[0].as_str(), "a");
    assert_ne!(ids[1].as_str(), "a");
}

#[test]
fn text_is_brought_into_one_form() {
    let messy = BlockContent::Paragraph {
        text: vec![
            marked("a", &[Mark::Italic, Mark::Bold]),
            marked("", &[]),
            marked("b\0", &[Mark::Bold, Mark::Italic, Mark::Bold]),
            marked(
                "c\r\nd",
                &[Mark::Color {
                    text: None,
                    background: None,
                }],
            ),
        ],
    };
    let tidy = vec![
        marked("ab", &[Mark::Bold, Mark::Italic]),
        text("c"),
        Inline::LineBreak,
        text("d"),
    ];
    let read = through_a_document(&[Block::new(messy)]);
    assert_eq!(read[0].content, BlockContent::Paragraph { text: tidy });
}

/// Browsers write every attribute of a mark, also one that is `null`.
#[test]
fn a_color_has_both_of_its_attributes() {
    let color = Mark::Color {
        text: Some(BlockColor::Rose),
        background: None,
    };
    let content = BlockContent::Paragraph {
        text: vec![marked("a", &[color])],
    };
    let nodes = write(&[Block::new(content)]).unwrap();
    let shown = format!("{nodes:?}");
    assert!(
        shown.contains(r#""background": Null, "text": Text("rose")"#),
        "{shown}"
    );
}

#[test]
fn what_can_only_be_read_is_refused_with_its_place() {
    let good = Block::new(paragraph("a"));
    let error = write(&[good.clone(), Block::new(unsupported())]).unwrap_err();
    let name = "canvas".to_owned();
    assert_eq!(error, WriteError::Unsupported { block: 1, name });
    let commented = BlockContent::Quote {
        text: vec![comment()],
    };
    let error = write(&[good.clone(), good, Block::new(commented)]).unwrap_err();
    assert_eq!(error, WriteError::Comment { block: 2 });

    let cell = TableCell {
        kind: CellKind::Data,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text: vec![comment()],
    };
    let rows = vec![TableRow { cells: vec![cell] }];
    let error = seed(&[Block::new(BlockContent::Table { rows })]).unwrap_err();
    assert_eq!(error, SeedError::Write(WriteError::Comment { block: 0 }));
}

#[test]
fn a_seed_loads_as_the_page() {
    let blocks = every_kind();
    let snapshot = seed(&blocks).unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let page = OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap();
    let mut read = read(&page.tree().unwrap());
    read[1].id = None;
    assert_eq!(read, blocks);

    let empty = seed(&[]).unwrap();
    assert_eq!(empty.as_bytes(), [0, 0]);
}

#[test]
fn a_page_that_is_too_large_is_refused() {
    let content = BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text: "a".repeat(17 << 20),
    };
    let error = seed(&[Block::new(content)]).unwrap_err();
    assert!(matches!(error, SeedError::Edit(_)), "{error}");
}

/// All that is left of a page is its blocks, and nothing of them may stop it from beginning again.
#[test]
fn a_page_begins_again_with_everything_that_could_be_read() {
    let comment = Mark::Comment {
        thread_id: crate::support::thread("t1"),
    };
    let commented = BlockContent::Paragraph {
        text: vec![marked("word", &[comment])],
    };
    let unknown = BlockContent::Unsupported {
        name: "fromTheFuture".to_owned(),
        text: "one\n\ntwo".to_owned(),
    };
    let had = [block("a", 0, commented), block("b", 1, unknown)];
    assert!(seed(&had).is_err());

    let snapshot = seed_again(&had).unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let page = OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap();
    let text = vec![
        text("one"),
        Inline::LineBreak,
        Inline::LineBreak,
        text("two"),
    ];
    let mut expected = had.clone();
    expected[1].content = BlockContent::Paragraph { text };
    assert_eq!(read(&page.tree().unwrap()), expected);
}
