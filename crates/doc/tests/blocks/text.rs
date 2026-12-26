//! The text for search, and what a page refers to.

use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, HeadingLevel, Inline, TableCell, TableRow,
};
use zettel_doc::blocks::{SearchText, links};
use zettel_doc::search::BlockKind;

use crate::support::{file_id, link, marked, page_id, paragraph, text, user_id};

fn heading(line: &str) -> BlockContent {
    BlockContent::Heading {
        level: HeadingLevel::Two,
        text: vec![text(line)],
    }
}

fn code(text: &str) -> BlockContent {
    BlockContent::Code {
        language: None,
        text: text.to_owned(),
    }
}

fn table(cells: Vec<Vec<Inline>>) -> BlockContent {
    let cell = |text| TableCell {
        kind: CellKind::Data,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text,
    };
    let cells = cells.into_iter().map(cell).collect();
    BlockContent::Table {
        rows: vec![TableRow { cells }],
    }
}

fn of(contents: Vec<BlockContent>) -> SearchText {
    let blocks: Vec<_> = contents.into_iter().map(Block::new).collect();
    SearchText::of(&blocks)
}

/// The lines after they were stored, headings with a `#`.
fn lines(text: &SearchText) -> Vec<String> {
    let stored = SearchText::from_stored(text.to_stored().to_owned());
    let line = |block: zettel_doc::search::Block<'_>| match block.kind {
        BlockKind::Heading => format!("# {}", block.text),
        BlockKind::Text => block.text.to_owned(),
    };
    stored.lines().map(line).collect()
}

#[test]
fn each_part_of_a_page_is_a_line() {
    let mixed = BlockContent::Paragraph {
        text: vec![
            text("one"),
            Inline::LineBreak,
            text("two"),
            Inline::Mention {
                id: None,
                user_id: user_id(),
            },
            text("three"),
            Inline::PageLink { page_id: page_id() },
            text(", four"),
        ],
    };
    let text = of(vec![
        heading("Title"),
        mixed,
        BlockContent::Paragraph { text: Vec::new() },
        code("fn a() {\n\n    b();\n}"),
        BlockContent::Divider,
        BlockContent::PageLink { page_id: page_id() },
        table(vec![vec![text("x")], vec![], vec![text("y")]]),
        BlockContent::Image {
            file_id: None,
            alt: "A lighthouse".to_owned(),
            width: None,
        },
        BlockContent::File {
            file_id: None,
            name: "a.pdf".to_owned(),
        },
        BlockContent::Unsupported {
            name: "canvas".to_owned(),
            text: "p\nq".to_owned(),
        },
    ]);
    assert_eq!(
        lines(&text),
        [
            "# Title",
            "one two three , four",
            "fn a() {",
            "b();",
            "}",
            "x",
            "y",
            "A lighthouse",
            "a.pdf",
            "p",
            "q",
        ]
    );
    assert_eq!(lines(&SearchText::default()), Vec::<String>::new());
}

#[test]
fn text_cannot_pass_for_a_heading() {
    let text = of(vec![
        paragraph("\u{1}a\0"),
        paragraph("b\n\u{1}c"),
        code("\u{1}d"),
        heading("\u{1}e"),
        heading(" \u{1} "),
    ]);
    assert_eq!(lines(&text), ["a", "b c", "d", "# e"]);
    assert!(!text.to_stored().contains('\0'));
}

#[test]
fn long_text_is_cut_after_a_line() {
    let line = "é".repeat(512);
    let fits = SearchText::MAX_BYTES / (line.len() + 1);
    let mut contents = vec![paragraph(&line); fits + 10];
    contents.push(paragraph("the end"));
    let text = of(contents);
    assert!(text.to_stored().len() <= SearchText::MAX_BYTES);
    let lines = lines(&text);
    assert_eq!(lines.len(), fits);
    assert!(lines.iter().all(|kept| *kept == line));

    // One huge line does not keep the rest of the page from being found.
    let huge = "x".repeat(SearchText::MAX_BYTES + 1);
    let text = of(vec![paragraph("a"), code(&huge), paragraph("b")]);
    assert_eq!(self::lines(&text), ["a", "b"]);
}

#[test]
fn links_are_found_wherever_they_are() {
    let page = |n| zettel_api::PageId(uuid::Uuid::from_u128(n));
    let file = |n| zettel_api::FileId(uuid::Uuid::from_u128(n));
    let to_page = |n| link(&format!("zettel:page/{}", page(n).0));
    let to_file = |n| link(&format!("zettel:file/{}", file(n).0));
    let contents = vec![
        BlockContent::Quote {
            text: vec![
                marked("a", &[to_page(1)]),
                marked("b", &[to_file(1), link("https://example.org")]),
                Inline::PageLink { page_id: page(2) },
                Inline::Mention {
                    id: None,
                    user_id: user_id(),
                },
            ],
        },
        table(vec![vec![
            marked("c", &[to_page(3)]),
            marked("d", &[to_file(2)]),
        ]]),
        BlockContent::PageLink { page_id: page(4) },
        BlockContent::PageLink { page_id: page(4) },
        BlockContent::Image {
            file_id: Some(file(3)),
            alt: String::new(),
            width: None,
        },
        BlockContent::File {
            file_id: Some(file_id()),
            name: String::new(),
        },
        BlockContent::File {
            file_id: None,
            name: String::new(),
        },
        code(&format!("zettel:page/{}", page(9).0)),
    ];
    let blocks: Vec<_> = contents.into_iter().map(Block::new).collect();
    let links = links(&blocks);
    assert_eq!(links.pages, [1, 2, 3, 4].map(page).into());
    let mut files = [1, 2, 3].map(file).to_vec();
    files.push(file_id());
    assert_eq!(links.files, files.into_iter().collect());
    assert_eq!(links.people, [user_id()].into());
}
