//! The text for search, and what a page refers to.

use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, HeadingLevel, ImageAlign, Inline, LongLines,
    TableCell, TableRow,
};
use zettel_doc::blocks::{SearchText, links};
use zettel_text::BlockKind;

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
        long_lines: LongLines::default(),
        text: text.to_owned(),
    }
}

/// What it says, and none of what makes it.
#[test]
fn an_html_block_is_found_by_what_it_shows() {
    let html = BlockContent::Html {
        height: None,
        text: "<style>p{}</style><h1>Trip \u{1}&amp; train</h1>\n<p>by\nnight".to_owned(),
    };
    assert_eq!(lines(&of(vec![html])), ["Trip & train", "by", "night"]);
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
    let line = |block: zettel_text::Block<'_>| match block.kind {
        BlockKind::Heading => format!("# {}", block.text),
        BlockKind::Text | BlockKind::Tag | BlockKind::Comment => block.text.to_owned(),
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
            align: ImageAlign::default(),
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

/// Whoever fills the index sees that there is more, and says so. If the text ended just where the index stops
/// reading, it would call the page whole. Neither counts the ends of lines, of which a page may have many.
#[test]
fn a_text_that_is_cut_is_longer_than_what_is_searched() {
    let searched = zettel_text::SEARCHED_TEXT;
    let length = |text: &SearchText| text.lines().map(|line| line.text.len()).sum::<usize>();
    for line in ["é".repeat(512), "é".repeat(20)] {
        for more in [0, 1, 3000] {
            let count = searched / line.len() + more;
            let mut contents = vec![paragraph(&line); count];
            contents.push(paragraph("the end"));
            let text = of(contents);
            let whole = count * line.len() + "the end".len();
            assert_eq!(length(&text), whole.min(SearchText::MAX_BYTES));
            assert!(whole <= searched || length(&text) > searched);
        }
    }
}

/// One huge line does not keep the rest of the page from being found, and is not left out without a word.
#[test]
fn an_endless_line_comes_last() {
    let endless = "x".repeat(SearchText::MAX_BYTES + 1);
    for contents in [
        vec![paragraph("a"), code(&endless), paragraph("b")],
        vec![
            code(&endless),
            paragraph("a"),
            code(&endless),
            paragraph("b"),
        ],
    ] {
        let text = of(contents);
        let lines = self::lines(&text);
        assert_eq!(lines.first().map(String::as_str), Some("a"));
        assert!(text.to_stored().len() > zettel_text::SEARCHED_TEXT);
    }
    let text = of(vec![paragraph("a"), code(&endless), paragraph("b")]);
    let lines = lines(&text);
    assert_eq!(lines[..2], ["a", "b"]);
    assert_eq!(lines.len(), 3);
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
            align: ImageAlign::default(),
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
