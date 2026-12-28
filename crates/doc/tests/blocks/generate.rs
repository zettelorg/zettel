//! Random blocks.

use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::select;
use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, CellSpan, CodeLanguage, HeadingLevel, HtmlHeight,
    Icon, ImageWidth, Indent, Inline, LinkHref, Mark, TableCell, TableRow, TextKind, TodoState,
};

use zettel_doc::blocks::write;
use zettel_doc::engine::{Attributes, Element, MarkName, Node, TextRun, Tree};

use crate::support::{block_id, commented, file_id, page_id, text_block, user_id};

/// Letters, white space of all sorts, and everything that means something in Markdown.
const CHARS: [&str; 52] = [
    "a",
    "b",
    "x",
    "Z",
    "é",
    "漢",
    "ß",
    "💡",
    "👩\u{200d}💻",
    "\u{301}",
    " ",
    " ",
    " ",
    "\t",
    "\u{a0}",
    "\u{3000}",
    "\u{b}",
    "\u{1}",
    "0",
    "1",
    "9",
    "\\",
    "`",
    "*",
    "_",
    "~",
    "[",
    "]",
    "(",
    ")",
    "<",
    ">",
    "&",
    "#",
    "+",
    "-",
    "=",
    "|",
    "!",
    ":",
    ".",
    "\"",
    "'",
    "$",
    "^",
    "{",
    "}",
    "/",
    "&amp;",
    "<u>",
    "<!-- -->",
    "<br>",
];

pub(crate) fn words() -> impl Strategy<Value = String> {
    vec(select(&CHARS[..]), 0..8).prop_map(|parts| parts.concat())
}

fn href() -> impl Strategy<Value = LinkHref> {
    let fixed = [
        "https://example.org",
        "https://example.org/a_(b)?c=<d>&amp;e=*f*|`g`\\",
        "mailto:ana@example.org",
    ];
    prop_oneof![
        select(fixed.to_vec()).prop_map(|address| LinkHref::parse(address).unwrap()),
        Just(LinkHref::page(page_id())),
        Just(LinkHref::file(file_id())),
    ]
}

/// The address of a block that shows its link as something else, with what Markdown has to write around.
fn web() -> impl Strategy<Value = LinkHref> {
    let fixed = [
        "https://example.org",
        "https://example.org/a_(b)?c=<d>&amp;e=*f*|`g`\\",
        "http://example.org/\"preview\"#[x](y)",
        "https://vimeo.com/76979871",
    ];
    select(fixed.to_vec()).prop_map(|address| LinkHref::parse(address).unwrap())
}

/// The words of a line, all under one link: what a block has that shows the link as something else. Without
/// an address it is the line as it came, which is more than a link nearly always, and such a block is a
/// paragraph then.
fn under(line: Vec<Inline>, href: Option<LinkHref>) -> Vec<Inline> {
    let Some(href) = href else {
        return line;
    };
    let link = Mark::Link { href: href.clone() };
    let words = line.into_iter().filter_map(|inline| match inline {
        Inline::Text { text, mut marks } => {
            marks.retain(|mark| !matches!(mark, Mark::Link { .. }));
            marks.push(link.clone());
            Some(Inline::Text { text, marks })
        }
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
    });
    let address = Inline::Text {
        text: href.as_str().to_owned(),
        marks: vec![link.clone()],
    };
    words.chain([address]).collect()
}

fn color() -> impl Strategy<Value = BlockColor> {
    select(BlockColor::ALL)
}

fn mark(colors: bool) -> impl Strategy<Value = Mark> {
    let color_mark = (option::of(color()), option::of(color())).prop_map(
        move |(text, background)| match colors {
            true => Mark::Color { text, background },
            false => Mark::Bold,
        },
    );
    prop_oneof![
        8 => select(vec![Mark::Bold, Mark::Italic, Mark::Underline, Mark::Strike, Mark::Code]),
        3 => href().prop_map(|href| Mark::Link { href }),
        1 => color_mark,
    ]
}

/// A line. Only one with `colors` can lose something in Markdown.
fn line(colors: bool) -> impl Strategy<Value = Vec<Inline>> {
    let text =
        (words(), vec(mark(colors), 0..3)).prop_map(|(text, marks)| Inline::Text { text, marks });
    let user_id = user_id();
    let page_id = page_id();
    let inline = prop_oneof![
        8 => text,
        2 => Just(Inline::LineBreak),
        1 => Just(Inline::Mention { id: Some(block_id("m")), user_id }),
        1 => Just(Inline::PageLink { page_id }),
    ];
    vec(inline, 0..5)
}

fn text_content(lossy: bool) -> impl Strategy<Value = BlockContent> {
    let level = select(vec![
        HeadingLevel::One,
        HeadingLevel::Two,
        HeadingLevel::Three,
    ]);
    let start = option::weighted(0.3, prop_oneof![0..12_u32, Just(999_999_999)]);
    let done = select(vec![TodoState::Open, TodoState::Done]);
    let icon = option::of(select(vec!["💡", "👩\u{200d}💻", "Über", "*é"]));
    // Markdown has no grey callout.
    let color = color().prop_map(move |color| match color == BlockColor::Grey && !lossy {
        true => BlockColor::Blue,
        false => color,
    });
    let details = (
        level,
        start,
        done,
        icon,
        color,
        option::weighted(0.8, web()),
    );
    (select(TextKind::ALL), details, line(lossy)).prop_map(
        |(kind, (level, start, state, icon, color, href), text)| match kind {
            TextKind::Paragraph => BlockContent::Paragraph { text },
            TextKind::Heading => BlockContent::Heading { level, text },
            TextKind::Bulleted => BlockContent::Bulleted { text },
            TextKind::Numbered => BlockContent::Numbered { start, text },
            TextKind::Todo => BlockContent::Todo { state, text },
            TextKind::Toggle => BlockContent::Toggle { text },
            TextKind::Quote => BlockContent::Quote { text },
            TextKind::Callout => BlockContent::Callout {
                icon: icon.map(|icon| Icon::try_from(icon.to_owned()).unwrap()),
                color,
                text,
            },
            TextKind::LinkPreview => BlockContent::LinkPreview {
                text: under(text, href),
            },
            TextKind::Embed => BlockContent::Embed {
                text: under(text, href),
            },
        },
    )
}

fn code() -> impl Strategy<Value = BlockContent> {
    let language = option::of(select(vec!["rust", "c++"]));
    let text = vec(words(), 0..4).prop_map(|lines| lines.join("\n"));
    (language, text).prop_map(|(language, text)| BlockContent::Code {
        language: language.map(|name| CodeLanguage::try_from(name.to_owned()).unwrap()),
        text,
    })
}

fn html(lossy: bool) -> impl Strategy<Value = BlockContent> {
    let height = option::of(40..=2000_u16).prop_map(move |height| height.filter(|_| lossy));
    let text = vec(words(), 0..4).prop_map(|lines| lines.join("\n"));
    (height, text).prop_map(|(height, text)| BlockContent::Html {
        height: height.map(|height| HtmlHeight::try_from(height).unwrap()),
        text,
    })
}

fn file(lossy: bool) -> impl Strategy<Value = BlockContent> {
    let width = option::of(10..=100_u8).prop_map(move |width| width.filter(|_| lossy));
    let id = option::of(Just(file_id()));
    let image = (id.clone(), words(), width).prop_map(|(file_id, alt, width)| {
        let width = width.map(|width| ImageWidth::try_from(width).unwrap());
        BlockContent::Image {
            file_id,
            alt,
            width,
        }
    });
    let file = (id, words()).prop_map(|(file_id, name)| BlockContent::File { file_id, name });
    prop_oneof![image, file]
}

/// Any table.
fn ragged_table() -> impl Strategy<Value = BlockContent> {
    let kind = select(vec![CellKind::Data, CellKind::Header]);
    let span = || prop_oneof![3 => Just(1_u8), 1 => 1..4_u8];
    let cell = (kind, span(), span(), line(true)).prop_map(|(kind, columns, rows, text)| {
        let span = |span| CellSpan::try_from(span).unwrap();
        TableCell {
            kind,
            columns: span(columns),
            rows: span(rows),
            text,
        }
    });
    let row = vec(cell, 0..4).prop_map(|cells| TableRow { cells });
    vec(row, 0..4).prop_map(|rows| BlockContent::Table { rows })
}

/// A table as Markdown has them: one row of headers, and as many cells in every row.
fn plain_table() -> impl Strategy<Value = BlockContent> {
    (1..4_usize, 1..4_usize)
        .prop_flat_map(|(columns, rows)| vec(vec(line(false), columns), rows))
        .prop_map(|rows| {
            let row = |(index, cells): (usize, Vec<Vec<Inline>>)| {
                let kind = match index {
                    0 => CellKind::Header,
                    _ => CellKind::Data,
                };
                let cell = |text| TableCell {
                    kind,
                    columns: CellSpan::MIN,
                    rows: CellSpan::MIN,
                    text,
                };
                TableRow {
                    cells: cells.into_iter().map(cell).collect(),
                }
            };
            let rows = rows.into_iter().enumerate().map(row).collect();
            BlockContent::Table { rows }
        })
}

fn content(lossy: bool) -> BoxedStrategy<BlockContent> {
    let table = if lossy {
        ragged_table().boxed()
    } else {
        plain_table().boxed()
    };
    prop_oneof![
        10 => text_content(lossy),
        1 => code(),
        1 => html(lossy),
        1 => Just(BlockContent::Divider),
        2 => file(lossy),
        1 => Just(BlockContent::PageLink { page_id: page_id() }),
        1 => table,
    ]
    .boxed()
}

/// Any blocks that can be written, in any form.
pub(crate) fn any_blocks() -> impl Strategy<Value = Vec<Block>> {
    vec((0..5_u8, content(true)), 0..8).prop_map(numbered)
}

/// The document of a page with things that cannot be written as blocks: comments, unknown nodes, blocks
/// without an id, an id that is there twice, and equal blocks in a row.
pub(crate) fn any_page() -> impl Strategy<Value = Vec<Node>> {
    let changes = vec((0..6_u8, any::<prop::sample::Index>()), 0..5);
    (any_blocks(), changes).prop_map(|(blocks, changes)| {
        let mut nodes = write(&blocks).unwrap();
        for (what, place) in changes {
            if nodes.is_empty() {
                nodes.push(text_block("a").into());
            }
            let place = place.index(nodes.len());
            let Node::Element(mut element) = nodes[place].clone() else {
                continue;
            };
            let id = "id".to_owned();
            match what {
                0 => nodes.insert(place, Element::new("canvas").into()),
                1 => nodes.insert(
                    place,
                    Element::new("poll").with_child(text_block("a\nb")).into(),
                ),
                2 => {
                    element.attributes.remove(&id);
                    nodes[place] = element.into();
                }
                3 => {
                    element.attributes.insert(id, "b0".into());
                    nodes[place] = element.into();
                }
                4 => {
                    element
                        .attributes
                        .insert(id, format!("c{}", nodes.len()).into());
                    nodes.insert(place, element.into());
                }
                _ if element.name != "codeBlock" => {
                    comment_on(&mut element.children);
                    nodes[place] = element.into();
                }
                _ => {}
            }
        }
        nodes
    })
}

/// The same, with marks on some of the code, which editors never write.
pub(crate) fn any_page_with_marked_code() -> impl Strategy<Value = Vec<Node>> {
    (any_page(), any::<bool>(), any::<bool>()).prop_map(|(mut nodes, is_known, is_marked)| {
        let marked = match is_known {
            true => commented("let a", "t"),
            false => TextRun::new("let a").with_mark(MarkName::plain("new"), Attributes::new()),
        };
        let code = Element::new("codeBlock").with_attribute("id", "code");
        let code = code.with_child(Node::Text(vec![marked.clone(), TextRun::new(" = 1;")]));
        nodes.insert(nodes.len() / 2, code.into());
        for node in &mut nodes {
            if let Node::Element(element) = node
                && element.name == "codeBlock"
                && is_marked
            {
                for node in &mut element.children {
                    if let Node::Text(runs) = node {
                        runs.iter_mut()
                            .for_each(|run| run.marks.extend(marked.marks.clone()));
                    }
                }
            }
        }
        nodes
    })
}

/// Whether an editor would open the page and keep all of its code.
pub(crate) fn has_sound_code(tree: &Tree) -> bool {
    tree.children.iter().all(|node| match node {
        Node::Element(element) if element.name == "codeBlock" => {
            element.children.iter().all(|node| match node {
                Node::Text(runs) => runs.iter().all(|run| run.marks.is_empty()),
                Node::Element(_) | Node::Foreign => false,
            })
        }
        Node::Element(_) | Node::Text(_) | Node::Foreign => true,
    })
}

/// Not for blocks of code, which editors would delete: see [`any_page_with_marked_code`].
fn comment_on(nodes: &mut [Node]) {
    for node in nodes {
        match node {
            Node::Element(element) => comment_on(&mut element.children),
            Node::Text(runs) => {
                for run in runs {
                    run.marks.extend(commented("", "t").marks);
                }
            }
            Node::Foreign => {}
        }
    }
}

/// Blocks that Markdown can express: only what can have children has any.
pub(crate) fn plain_blocks() -> impl Strategy<Value = Vec<Block>> {
    vec((0..5_u8, content(false)), 0..8).prop_map(|blocks| {
        let mut deepest = 0;
        let mut place = |(indent, content): (u8, BlockContent)| {
            let indent = indent.min(deepest);
            deepest = indent + u8::from(can_have_children(&content));
            (indent, content)
        };
        numbered(blocks.into_iter().map(&mut place).collect())
    })
}

/// In Markdown, that is. A line that shows its link as something else is a paragraph there.
fn can_have_children(content: &BlockContent) -> bool {
    let alone = [
        TextKind::Paragraph,
        TextKind::Heading,
        TextKind::LinkPreview,
        TextKind::Embed,
    ];
    content
        .as_line()
        .is_some_and(|(kind, _)| !alone.contains(&kind))
}

/// Blocks with the ids `b0`, `b1` and so on.
fn numbered(blocks: Vec<(u8, BlockContent)>) -> Vec<Block> {
    let block = |(index, (indent, content))| Block {
        id: Some(block_id(&format!("b{index}"))),
        indent: Indent::try_from(indent).unwrap(),
        content,
    };
    blocks.into_iter().enumerate().map(block).collect()
}

/// The one form of blocks, written a second time and more simply, for blocks without line ends and
/// NUL characters in their text.
pub(crate) fn tidy(blocks: &[Block]) -> Vec<Block> {
    let mut deepest = 0;
    let mut tidy = blocks.to_vec();
    for block in &mut tidy {
        let indent = block.indent.get().min(deepest);
        deepest = indent + 1;
        block.indent = Indent::try_from(indent).unwrap();
        match &mut block.content {
            BlockContent::Paragraph { text }
            | BlockContent::Heading { text, .. }
            | BlockContent::Bulleted { text }
            | BlockContent::Numbered { text, .. }
            | BlockContent::Todo { text, .. }
            | BlockContent::Toggle { text }
            | BlockContent::Quote { text }
            | BlockContent::Callout { text, .. } => tidy_line(text),
            // What shows a link as something else has a line that is the link. Any other is a paragraph.
            BlockContent::LinkPreview { text } | BlockContent::Embed { text } => {
                tidy_line(text);
                if !is_one_link(text) {
                    let text = std::mem::take(text);
                    block.content = BlockContent::Paragraph { text };
                }
            }
            BlockContent::Table { rows } => {
                let cells = rows.iter_mut().flat_map(|row| &mut row.cells);
                cells.for_each(|cell| tidy_line(&mut cell.text));
            }
            BlockContent::Code { .. }
            | BlockContent::Html { .. }
            | BlockContent::Divider
            | BlockContent::Image { .. }
            | BlockContent::File { .. }
            | BlockContent::PageLink { .. }
            | BlockContent::Unsupported { .. } => {}
        }
    }
    tidy
}

/// Whether all the words of a line are under one link to another site, with nothing but spaces beside it.
fn is_one_link(line: &[Inline]) -> bool {
    let mut addresses = Vec::new();
    for inline in line {
        let Inline::Text { text, marks } = inline else {
            return false;
        };
        let links = marks.iter().filter_map(|mark| match mark {
            Mark::Link { href } => Some(href),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Color { .. }
            | Mark::Comment { .. } => None,
        });
        let before = addresses.len();
        addresses.extend(links);
        if addresses.len() == before && text.chars().any(|letter| letter != ' ') {
            return false;
        }
    }
    let is_same = addresses.windows(2).all(|pair| pair[0] == pair[1]);
    is_same && addresses.first().is_some_and(|href| href.web().is_some())
}

fn tidy_line(line: &mut Vec<Inline>) {
    let mut tidy: Vec<Inline> = Vec::new();
    for inline in line.drain(..) {
        let Inline::Text { text, marks } = inline else {
            tidy.push(inline);
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let marks = tidy_marks(&marks);
        if let Some(Inline::Text {
            text: last,
            marks: same,
        }) = tidy.last_mut()
            && *same == marks
        {
            last.push_str(&text);
        } else {
            tidy.push(Inline::Text { text, marks });
        }
    }
    *line = tidy;
}

fn tidy_marks(marks: &[Mark]) -> Vec<Mark> {
    const NO_COLOR: Mark = Mark::Color {
        text: None,
        background: None,
    };
    let mut sorted: Vec<_> = marks.iter().filter(|mark| **mark != NO_COLOR).collect();
    sorted.sort();
    let kind = |mark: &Mark| serde_json::to_value(mark).unwrap()["type"].clone();
    let mut tidy: Vec<Mark> = Vec::new();
    for mark in sorted {
        if tidy.iter().all(|other| kind(other) != kind(mark)) {
            tidy.push(mark.clone());
        }
    }
    tidy
}

/// Markdown and pieces of it in any order, with words that no other place has: `w0w`, `w1w` and so on.
pub(crate) fn any_markdown() -> impl Strategy<Value = (String, usize)> {
    const PIECES: [&str; 86] = [
        "(zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120001)",
        "(zettel:user/0190b2f0-7c3a-7e4b-9a51-0242ac120003)",
        "[Trip \\[2026\\]",
        "[@Ana_B",
        "\r\n",
        "\0",
        "| x |\n| --- |\n| ",
        "| x | y |\n|---|---|\n| ",
        "|\n| ",
        "|\n| ",
        " | ",
        " | ",
        "\n",
        "\n",
        "\n",
        "\n\n",
        "\n\n",
        " ",
        " ",
        "    ",
        "\t",
        "> ",
        "> ",
        "- ",
        "- ",
        "* ",
        "1. ",
        "7) ",
        "# ",
        "##### ",
        "---",
        "===",
        "```",
        "~~~",
        "`",
        "``",
        "**",
        "*",
        "_",
        "__",
        "~~",
        "~",
        "|",
        "|",
        "| --- |",
        "|---|---|",
        "--- | ---",
        "[",
        "]",
        "](",
        ")",
        "![",
        "[ ] ",
        "[x] ",
        "]: ",
        "<",
        ">",
        "\\",
        "&",
        "&amp;",
        "&#32;",
        "\"",
        "https://example.org",
        "javascript:",
        "zettel:file/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
        "<details>",
        "<details><summary>",
        "<summary>",
        "</summary>",
        "</details>",
        "\n</details>\n",
        "<u>",
        "</u>",
        "<br>",
        "<!-- -->",
        "<!-- icon -->",
        "<!--",
        "-->",
        "<div>",
        "</div>",
        "<script>",
        "> [!NOTE]\n",
        "[!TIP]",
        "💡",
        "é",
        ":",
    ];
    vec(option::weighted(0.6, select(&PIECES[..])), 0..60).prop_map(|parts| {
        let mut markdown = String::new();
        let mut words = 0;
        for part in parts {
            if let Some(piece) = part {
                markdown.push_str(piece);
            } else {
                markdown.push_str(&format!("w{words}w"));
                words += 1;
            }
        }
        (markdown, words)
    })
}
