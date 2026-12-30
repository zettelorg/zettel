//! From documents to blocks, whatever is in them.

use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, CellSpan, HeadingLevel, HtmlHeight, Icon,
    ImageAlign, ImageWidth, Inline, LongLines, Mark, TableCell, TableRow, ThreadId, TodoState,
};
use zettel_doc::blocks::read;
use zettel_doc::engine::{AttrValue, Attributes, Element, MarkName, Node, Number, TextRun};

use crate::support::{
    FILE, PAGE, USER, block_id, commented, file_id, link, marked, page_id, paragraph, text,
    text_block, tree, user_id,
};

fn read_all(nodes: Vec<Node>) -> Vec<Block> {
    read(&tree(nodes))
}

fn read_one(element: Element) -> BlockContent {
    let mut blocks = read_all(vec![element.into()]);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    blocks.remove(0).content
}

fn of_kind(kind: &str) -> Element {
    text_block("a").with_attribute("kind", kind)
}

fn line() -> Vec<Inline> {
    vec![text("a")]
}

#[test]
fn each_kind_of_text_block() {
    let icon = Some(Icon::try_from("💡".to_owned()).unwrap());
    let heading = |level| BlockContent::Heading {
        level,
        text: line(),
    };
    let todo = |state| BlockContent::Todo {
        state,
        text: line(),
    };
    let numbered = |start| BlockContent::Numbered {
        start,
        text: line(),
    };
    let callout = |icon, color| BlockContent::Callout {
        icon,
        color,
        text: line(),
    };
    let large = Number::new(4_294_967_295.0).unwrap();
    let half = Number::new(1.5).unwrap();
    let cases = [
        (text_block("a"), paragraph("a")),
        (of_kind("paragraph"), paragraph("a")),
        (of_kind("canvas"), paragraph("a")),
        (text_block("a").with_attribute("kind", 1), paragraph("a")),
        (
            of_kind("heading").with_attribute("level", 1),
            heading(HeadingLevel::One),
        ),
        (
            of_kind("heading").with_attribute("level", 2),
            heading(HeadingLevel::Two),
        ),
        (
            of_kind("heading").with_attribute("level", 3),
            heading(HeadingLevel::Three),
        ),
        (of_kind("heading"), heading(HeadingLevel::Three)),
        (
            of_kind("heading").with_attribute("level", 0),
            heading(HeadingLevel::Three),
        ),
        (
            of_kind("heading").with_attribute("level", "1"),
            heading(HeadingLevel::Three),
        ),
        (of_kind("bulleted"), BlockContent::Bulleted { text: line() }),
        (of_kind("numbered"), numbered(None)),
        (
            of_kind("numbered").with_attribute("start", 4),
            numbered(Some(4)),
        ),
        (
            of_kind("numbered").with_attribute("start", 0),
            numbered(Some(0)),
        ),
        (
            of_kind("numbered").with_attribute("start", -1),
            numbered(None),
        ),
        (
            of_kind("numbered").with_attribute("start", AttrValue::Number(large)),
            numbered(Some(u32::MAX)),
        ),
        (
            of_kind("numbered").with_attribute("start", AttrValue::Number(half)),
            numbered(None),
        ),
        (of_kind("todo"), todo(TodoState::Open)),
        (
            of_kind("todo").with_attribute("checked", false),
            todo(TodoState::Open),
        ),
        (
            of_kind("todo").with_attribute("checked", true),
            todo(TodoState::Done),
        ),
        (
            of_kind("todo").with_attribute("checked", "true"),
            todo(TodoState::Open),
        ),
        (of_kind("toggle"), BlockContent::Toggle { text: line() }),
        (of_kind("quote"), BlockContent::Quote { text: line() }),
        (of_kind("callout"), callout(None, BlockColor::Grey)),
        (
            of_kind("callout")
                .with_attribute("icon", "💡")
                .with_attribute("color", "rose"),
            callout(icon, BlockColor::Rose),
        ),
        (
            of_kind("callout")
                .with_attribute("icon", "a")
                .with_attribute("color", "red"),
            callout(None, BlockColor::Grey),
        ),
    ];
    for (element, content) in cases {
        assert_eq!(read_one(element.clone()), content, "{element:?}");
    }
}

#[test]
fn each_other_block() {
    let image = |file_id, alt: &str, width| BlockContent::Image {
        file_id,
        alt: alt.to_owned(),
        width,
        align: ImageAlign::Start,
    };
    let aligned = |align| BlockContent::Image {
        file_id: None,
        alt: String::new(),
        width: None,
        align,
    };
    let file = |file_id, name: &str| BlockContent::File {
        file_id,
        name: name.to_owned(),
    };
    let width = |width| Some(ImageWidth::try_from(width).unwrap());
    let new = Element::new;
    let cases = [
        (new("divider"), BlockContent::Divider),
        (new("image"), image(None, "", None)),
        (
            new("image")
                .with_attribute("fileId", FILE)
                .with_attribute("alt", "a\nb")
                .with_attribute("width", 50),
            image(Some(file_id()), "a b", width(50)),
        ),
        (
            new("image")
                .with_attribute("fileId", "../secret")
                .with_attribute("width", 9),
            image(None, "", None),
        ),
        (
            new("image").with_attribute("align", "center"),
            aligned(ImageAlign::Center),
        ),
        (
            new("image").with_attribute("align", "end"),
            aligned(ImageAlign::End),
        ),
        (
            new("image").with_attribute("align", "above"),
            aligned(ImageAlign::Start),
        ),
        // One form for an id: without hyphens it is none.
        (
            new("file").with_attribute("fileId", FILE.replace('-', "")),
            file(None, ""),
        ),
        (
            new("file")
                .with_attribute("fileId", FILE)
                .with_attribute("name", "a.pdf"),
            file(Some(file_id()), "a.pdf"),
        ),
        (
            new("pageBlock").with_attribute("pageId", PAGE),
            BlockContent::PageLink { page_id: page_id() },
        ),
        (new("table"), BlockContent::Table { rows: Vec::new() }),
    ];
    for (element, content) in cases {
        assert_eq!(read_one(element.clone()), content, "{element:?}");
    }
}

#[test]
fn code_has_no_marks_and_keeps_its_lines() {
    let code = Element::new("codeBlock")
        .with_attribute("language", "Rust")
        .with_child(TextRun::new("a\r\n").with_mark(MarkName::plain("bold"), Attributes::new()))
        .with_child(TextRun::new("\tb\n"));
    let BlockContent::Code { language, text, .. } = read_one(code) else {
        panic!("no code");
    };
    assert_eq!(language.unwrap().as_str(), "rust");
    assert_eq!(text, "a\n\n\tb\n");
    let unknown = Element::new("codeBlock").with_attribute("language", "a b");
    let empty = BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text: String::new(),
    };
    assert_eq!(read_one(unknown), empty);
}

#[test]
fn long_lines_of_code_scroll_unless_it_says_that_they_are_broken() {
    for (stored, expected) in [
        (None, LongLines::Scroll),
        (Some("wrap"), LongLines::Wrap),
        (Some("fold"), LongLines::Scroll),
    ] {
        let code = Element::new("codeBlock").with_child(TextRun::new("a"));
        let code = match stored {
            Some(stored) => code.with_attribute("longLines", stored),
            None => code,
        };
        let BlockContent::Code { long_lines, .. } = read_one(code) else {
            panic!("no code");
        };
        assert_eq!(long_lines, expected, "{stored:?}");
    }
}

#[test]
fn code_that_is_shown_as_html_is_a_block_of_its_own() {
    let node = |view: &str, height: i32| {
        let node = Element::new("codeBlock").with_attribute("language", "html");
        let node = node.with_attribute("view", view);
        read_one(
            node.with_attribute("height", height)
                .with_child(TextRun::new("<p>\n")),
        )
    };
    let html = |height: Option<u16>| BlockContent::Html {
        height: height.map(|height| HtmlHeight::try_from(height).unwrap()),
        text: "<p>\n".to_owned(),
    };
    for (height, read) in [
        (40, Some(40)),
        (2000, Some(2000)),
        (39, None),
        (2001, None),
        (-1, None),
        (70_000, None),
    ] {
        assert_eq!(node("html", height), html(read), "{height}");
    }
    let BlockContent::Code { language, .. } = node("something new", 100) else {
        panic!("what is not known is code");
    };
    assert_eq!(language.unwrap().as_str(), "html");
}

#[test]
fn a_table_has_cells_only() {
    let cell = |kind, columns: u8, rows: u8, line: &str| TableCell {
        kind,
        columns: CellSpan::try_from(columns).unwrap(),
        rows: CellSpan::try_from(rows).unwrap(),
        text: vec![text(line)],
    };
    let header = Element::new("tableHeader")
        .with_attribute("colspan", 2)
        .with_attribute("rowspan", 101)
        .with_child(TextRun::new("a"));
    let data = Element::new("tableCell")
        .with_attribute("colspan", 0)
        .with_attribute("rowspan", 3)
        .with_child(TextRun::new("b"));
    let row = Element::new("tableRow")
        .with_child(header)
        .with_child(data)
        .with_child(TextRun::new("c"))
        .with_child(Element::new("divider"));
    let table = Element::new("table")
        .with_child(row)
        .with_child(Element::new("tableRow"))
        .with_child(text_block("d"))
        .with_child(Element::new("divider"));
    let rows = vec![
        TableRow {
            cells: vec![
                cell(CellKind::Header, 2, 1, "a"),
                cell(CellKind::Data, 1, 3, "b"),
                cell(CellKind::Data, 1, 1, "c"),
            ],
        },
        TableRow { cells: Vec::new() },
        TableRow {
            cells: vec![cell(CellKind::Data, 1, 1, "d")],
        },
    ];
    assert_eq!(read_one(table), BlockContent::Table { rows });
}

#[test]
fn everything_inside_a_line() {
    let line = Element::new("textBlock")
        .with_child(TextRun::new("a\0"))
        .with_child(TextRun::new("b"))
        .with_child(Element::new("hardBreak"))
        .with_child(
            Element::new("mention")
                .with_attribute("id", "m")
                .with_attribute("userId", USER),
        )
        .with_child(Element::new("mention").with_attribute("userId", USER))
        .with_child(Element::new("mention").with_attribute("userId", "nobody"))
        .with_child(Element::new("mention"))
        .with_child(Element::new("pageLink").with_attribute("pageId", PAGE))
        .with_child(Element::new("pageLink").with_attribute("pageId", ""))
        .with_child(Element::new("emoji").with_child(TextRun::new("c\nd")))
        .with_child(Node::Foreign);
    let wanted = vec![
        text("ab"),
        Inline::LineBreak,
        Inline::Mention {
            id: Some(block_id("m")),
            user_id: user_id(),
        },
        Inline::Mention {
            id: None,
            user_id: user_id(),
        },
        Inline::PageLink { page_id: page_id() },
        text("c"),
        Inline::LineBreak,
        text("d"),
    ];
    assert_eq!(read_one(line), BlockContent::Paragraph { text: wanted });
}

#[test]
fn marks_are_a_set_in_a_fixed_order() {
    let with = |name: &str, value: &str| Attributes::from([(name.to_owned(), value.into())]);
    let thread = |name: &str| commented("", name).marks;
    let mut run = TextRun::new("a")
        .with_mark(MarkName::plain("comment--x"), with("threadId", "no id"))
        .with_mark(MarkName::plain("color"), with("background", "blue"))
        .with_mark(MarkName::plain("link"), with("href", "https://example.org"))
        .with_mark(MarkName::plain("highlight"), Attributes::new())
        .with_mark(MarkName::plain("strike"), Attributes::new())
        .with_mark(MarkName::plain("bold"), Attributes::new());
    run.marks.extend(thread("t2"));
    run.marks.extend(thread("t1"));
    let comment = |name: &str| Mark::Comment {
        thread_id: crate::support::thread(name),
    };
    let marks = [
        Mark::Bold,
        Mark::Strike,
        link("https://example.org"),
        Mark::Color {
            text: None,
            background: Some(BlockColor::Blue),
        },
        comment("t1"),
        comment("t2"),
    ];
    let text = vec![marked("a", &marks)];
    let element = Element::new("textBlock").with_child(run);
    assert_eq!(read_one(element), BlockContent::Paragraph { text });
}

/// The id of a thread is a UUID in the letters that the server writes. Anything else is no comment: the
/// browser of anybody who may edit can write such a mark, and nothing may take it for a thread.
#[test]
fn a_comment_mark_without_the_id_of_a_thread_is_no_mark() {
    let id = "0190b2f0-7c3a-7e4b-9a51-0242ac12000a";
    let mark = |written: &str| {
        let name = MarkName::overlapping("comment", &[("threadId", Some(written))]);
        let attributes = Attributes::from([("threadId".to_owned(), written.into())]);
        TextRun::new("a").with_mark(name, attributes)
    };
    let read = |run: TextRun| read_one(Element::new("textBlock").with_child(run));
    let plain = BlockContent::Paragraph {
        text: vec![text("a")],
    };
    let not_ids = [
        "t1".to_owned(),
        String::new(),
        id.to_uppercase(),
        id.replace('-', ""),
        format!("{{{id}}}"),
        format!("urn:uuid:{id}"),
        format!(" {id}"),
        format!("{id}\0"),
    ];
    for written in not_ids {
        assert_eq!(read(mark(&written)), plain, "{written:?}");
    }
    let no_text = TextRun::new("a").with_mark(MarkName::plain("comment"), Attributes::new());
    assert_eq!(read(no_text), plain);
    let number = Attributes::from([("threadId".to_owned(), 7.into())]);
    let numbered = TextRun::new("a").with_mark(MarkName::plain("comment--n"), number);
    assert_eq!(read(numbered), plain);

    let thread_id = ThreadId(uuid::Uuid::parse_str(id).unwrap());
    let with_comment = BlockContent::Paragraph {
        text: vec![marked("a", &[Mark::Comment { thread_id }])],
    };
    assert_eq!(read(mark(id)), with_comment);
}

#[test]
fn a_link_that_is_not_allowed_leaves_its_text() {
    for address in ["javascript:alert(1)", "/relative", "", "zettel:page/1"] {
        let href = Attributes::from([("href".to_owned(), address.into())]);
        let element = Element::new("textBlock")
            .with_child(TextRun::new("a").with_mark(MarkName::plain("link"), href))
            .with_child(TextRun::new("b"));
        assert_eq!(read_one(element), paragraph("ab"), "{address}");
    }
}

#[test]
fn an_indent_is_at_most_one_more_than_the_one_above() {
    let shown = |indents: &[i32]| {
        let block = |indent: &i32| text_block("a").with_attribute("indent", *indent).into();
        let blocks = read_all(indents.iter().map(block).collect());
        blocks
            .iter()
            .map(|block| block.indent.get())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&[3, 3, 3, 0, 2, 1]), [0, 1, 2, 0, 1, 1]);
    assert_eq!(shown(&[-1, 1, -5]), [0, 1, 0]);
    let deep: Vec<i32> = (0..40).collect();
    assert_eq!(shown(&deep).last(), Some(&32));
    assert_eq!(shown(&[1_000_000; 40]).last(), Some(&32));

    let half = AttrValue::Number(Number::new(1.5).unwrap());
    for (value, indent) in [(half, 1), ("1".into(), 0), (true.into(), 0)] {
        let second = text_block("a").with_attribute("indent", value).into();
        let blocks = read_all(vec![text_block("a").into(), second]);
        assert_eq!(blocks[1].indent.get(), indent);
    }
}

#[test]
fn a_wrong_id_is_none() {
    for (id, wanted) in [("k3j9.1-2", Some("k3j9.1-2")), ("", None), ("a b", None)] {
        let blocks = read_all(vec![text_block("a").with_attribute("id", id).into()]);
        assert_eq!(blocks[0].id, wanted.map(block_id), "{id:?}");
    }
}

#[test]
fn an_unknown_node_shows_all_of_its_text() {
    let unsupported = |name: &str, text: &str| BlockContent::Unsupported {
        name: name.to_owned(),
        text: text.to_owned(),
    };
    let columns = Element::new("columns")
        .with_attribute("indent", 1)
        .with_child(
            Element::new("column")
                .with_child(text_block("a"))
                .with_child(text_block("b")),
        )
        .with_child(Element::new("column").with_child(Node::Foreign))
        .with_child(TextRun::new("c").with_mark(MarkName::plain("bold"), Attributes::new()));
    let blocks = read_all(vec![text_block("x").into(), columns.into()]);
    assert_eq!(blocks[1].content, unsupported("columns", "a\nb\nc"));
    assert_eq!(blocks[1].indent.get(), 1);

    // Where no editor puts text, it is shown all the same.
    let divider = Element::new("divider").with_child(TextRun::new("a"));
    assert_eq!(read_one(divider), unsupported("divider", "a"));
    let link = Element::new("pageBlock").with_child(TextRun::new("a"));
    assert_eq!(read_one(link), unsupported("pageBlock", "a"));
    assert_eq!(
        read_one(Element::new("tableRow")),
        unsupported("tableRow", "")
    );
}

#[test]
fn what_is_no_block_at_all_is_left_out() {
    let nodes = vec![
        Node::Foreign,
        TextRun::new("stray").into(),
        TextRun::new("").into(),
        Element::new("pageBlock")
            .with_attribute("pageId", "1")
            .into(),
        text_block("a").with_attribute("indent", 1).into(),
    ];
    let blocks = read_all(nodes);
    let contents: Vec<_> = blocks.iter().map(|block| block.content.clone()).collect();
    assert_eq!(contents, [paragraph("stray"), paragraph("a")]);
    assert_eq!(read_all(Vec::new()), []);
}
