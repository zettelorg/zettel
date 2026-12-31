//! Markdown that others wrote, and what one side has no place for.

use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, HeadingLevel, HtmlHeight, ImageAlign, ImageWidth,
    Inline, LongLines, Mark, MarkdownLoss, TableRow, TodoState,
};
use zettel_doc::markdown::render;

use crate::markdown_support::{
    callout, cell, code, heading, line, names, numbered, one, page, parse, read, table, todo,
};
use crate::support::{
    FILE, PAGE, USER, file_id, link, marked, page_id, paragraph, text, user_id, without_ids,
};

#[test]
fn html_is_text() {
    let cases = [
        (
            "<script>alert(1)</script>",
            vec!["<script>alert(1)</script>"],
        ),
        ("<div onclick=x>\n\na", vec!["<div onclick=x>", "a"]),
        (
            "a <b>c</b> <img src=x onerror=y>",
            vec!["a <b>c</b> <img src=x onerror=y>"],
        ),
        ("<u>a", vec!["<u>a"]),
        ("a</u>", vec!["a</u>"]),
        ("a <!-- b -->", vec!["a <!-- b -->"]),
        ("</details>", vec!["</details>"]),
        (
            "<details open><summary>a</summary>",
            vec!["<details open><summary>a</summary>"],
        ),
        ("a<!-- -->b", vec!["ab"]),
        ("💡<!-- icon --> a", vec!["💡<!-- icon --> a"]),
    ];
    for (markdown, lines) in cases {
        let wanted = lines.into_iter().map(|line| Block::new(paragraph(line)));
        let wanted: Vec<_> = wanted.collect();
        assert_eq!(read(markdown), wanted, "{markdown}");
    }
}

#[test]
fn what_blocks_have_no_place_for_is_named() {
    let a = || paragraph("a");
    let linked = |line: &str, address: &str| BlockContent::Paragraph {
        text: vec![marked(line, &[link(address)])],
    };
    let web = "https://example.org/a.png";
    let to_file = format!("zettel:file/{FILE}");
    let three = HeadingLevel::Three;
    let cases = [
        (
            "#### a".to_owned(),
            MarkdownLoss::HeadingLevel,
            heading(three, "a"),
        ),
        (
            format!("![a]({web})"),
            MarkdownLoss::Image,
            linked("a", web),
        ),
        (format!("![]({web})"), MarkdownLoss::Image, linked(web, web)),
        (
            format!("[![a]({web})](https://b.org)"),
            MarkdownLoss::Image,
            linked("a", "https://b.org"),
        ),
        (
            format!("[a]({web} \"b\")"),
            MarkdownLoss::LinkTitle,
            linked("a", web),
        ),
        (
            "[a](javascript:alert(1))".to_owned(),
            MarkdownLoss::Address,
            a(),
        ),
        ("[a](notes.md)".to_owned(), MarkdownLoss::Address, a()),
        (
            "[](notes.md)".to_owned(),
            MarkdownLoss::Address,
            paragraph("notes.md"),
        ),
        ("[a](zettel:user/1)".to_owned(), MarkdownLoss::Address, a()),
        (
            "[b]: https://b.org\n\na".to_owned(),
            MarkdownLoss::LinkDefinition,
            a(),
        ),
        (
            "```c no_run\na\n```".to_owned(),
            MarkdownLoss::CodeInfo,
            code(Some("c"), "a"),
        ),
        (
            "```{.c}\na\n```".to_owned(),
            MarkdownLoss::CodeInfo,
            code(None, "a"),
        ),
        (
            "| a |\n| :-: |".to_owned(),
            MarkdownLoss::TableAlignment,
            table(&[&["a"]]),
        ),
        (
            "1. [x] a".to_owned(),
            MarkdownLoss::ListNumber,
            todo(TodoState::Done, "a"),
        ),
        (
            format!("# ![a]({to_file})"),
            MarkdownLoss::Image,
            BlockContent::Heading {
                level: HeadingLevel::One,
                text: vec![marked("a", &[link(&to_file)])],
            },
        ),
    ];
    for (markdown, loss, content) in cases {
        let parsed = parse(&markdown).unwrap();
        assert_eq!(parsed.blocks, [Block::new(content)], "{markdown}");
        assert_eq!(parsed.lost, [loss].into(), "{markdown}");
    }
}

#[test]
fn links_can_be_written_in_every_way() {
    let web = "https://example.org";
    for markdown in ["<https://example.org>", "[](https://example.org)"] {
        assert_eq!(
            read(markdown),
            without_ids(&line(vec![marked(web, &[link(web)])]))
        );
    }
    let blocks = read("<a@b.c>");
    let mail = marked("a@b.c", &[link("mailto:a@b.c")]);
    assert_eq!(blocks, without_ids(&line(vec![mail])));
    let defined = "[a][B] [b][]\n\n[b]: https://example.org\n";
    let wanted = line(vec![
        marked("a", &[link(web)]),
        text(" "),
        marked("b", &[link(web)]),
    ]);
    assert_eq!(read(defined), without_ids(&wanted));
}

/// Whoever writes a link to a page or a person may write what they like in it.
#[test]
fn the_words_in_a_link_are_kept() {
    let own = |words: &str, marks: &[Mark]| {
        let mut marks = marks.to_vec();
        marks.push(link(&format!("zettel:page/{PAGE}")));
        marked(words, &marks)
    };
    let page_link = Inline::PageLink { page_id: page_id() };
    let mention = Inline::Mention {
        id: None,
        user_id: user_id(),
    };
    let bold = &[Mark::Bold];
    let page = format!("(zettel:page/{PAGE})");
    let user = format!("(zettel:user/{USER})");
    let cases = [
        (
            format!("x [see the notes]{page}"),
            vec![text("x "), own("see the notes", &[])],
        ),
        (
            format!("[see **the** notes]{page}"),
            vec![own("see ", &[]), own("the", bold), own(" notes", &[])],
        ),
        (
            format!("x [Trip \\[2026\\]]{page}"),
            vec![text("x "), page_link.clone()],
        ),
        (format!("x []{page}"), vec![text("x "), page_link]),
        (
            format!("x [Page]{page}"),
            vec![text("x "), own("Page", &[])],
        ),
        (format!("[@Ana_B]{user}"), vec![mention.clone()]),
        (format!("[Ana_B]{user}"), vec![mention.clone()]),
        (format!("[]{user}"), vec![mention.clone()]),
        (
            format!("[Ana_B, **who** asked]{user} b"),
            vec![
                mention.clone(),
                text(", "),
                marked("who", bold),
                text(" asked b"),
            ],
        ),
        (
            format!("[Ana_Bee]{user}"),
            vec![mention.clone(), text(" Ana_Bee")],
        ),
        (
            format!("[a colleague]{user}"),
            vec![mention, text(" a colleague")],
        ),
    ];
    for (markdown, inlines) in cases {
        assert_eq!(read(&markdown), without_ids(&line(inlines)), "{markdown}");
    }
}

/// There is no picture inside a line of ours, but there is a place for it right below.
#[test]
fn an_image_in_an_item_is_its_child() {
    let blocks = read(&format!("- ![a](zettel:file/{FILE})\n- b"));
    let kinds: Vec<_> = blocks
        .iter()
        .map(|block| (block.indent.get(), block.content.as_line().is_some()))
        .collect();
    assert_eq!(kinds, [(0, true), (1, false), (0, true)]);
}

#[test]
fn numbers_go_on_after_a_todo() {
    let parsed = parse("1. a\n2. [ ] b\n3. c\n4. d").unwrap();
    let contents: Vec<_> = parsed
        .blocks
        .into_iter()
        .map(|block| block.content)
        .collect();
    let wanted = [
        numbered(None, "a"),
        todo(TodoState::Open, "b"),
        numbered(Some(3), "c"),
        numbered(None, "d"),
    ];
    assert_eq!(contents, wanted);
}

#[test]
fn what_markdown_has_no_place_for_is_named() {
    let color = Mark::Color {
        text: Some(BlockColor::Rose),
        background: None,
    };
    let thread_id = crate::support::thread("t");
    let image = BlockContent::Image {
        file_id: Some(file_id()),
        alt: "a".to_owned(),
        width: Some(ImageWidth::try_from(50).unwrap()),
        align: ImageAlign::default(),
    };
    let centered = BlockContent::Image {
        file_id: Some(file_id()),
        alt: "a".to_owned(),
        width: None,
        align: ImageAlign::Center,
    };
    let wrapped = BlockContent::Code {
        language: None,
        long_lines: LongLines::Wrap,
        text: "a".to_owned(),
    };
    let unknown = BlockContent::Unsupported {
        name: "canvas".to_owned(),
        text: "a\nb".to_owned(),
    };
    let cases = [
        (
            line(vec![marked("a", std::slice::from_ref(&color)), text("b")]),
            MarkdownLoss::Color,
            "ab\n".to_owned(),
        ),
        (
            line(vec![marked("a", &[Mark::Comment { thread_id }])]),
            MarkdownLoss::Comment,
            "a\n".to_owned(),
        ),
        (
            one(callout(BlockColor::Grey, None, "a")),
            MarkdownLoss::Color,
            "> [!NOTE]\n> a\n".to_owned(),
        ),
        (
            one(image),
            MarkdownLoss::ImageWidth,
            format!("![a](zettel:file/{FILE})\n"),
        ),
        (
            one(centered),
            MarkdownLoss::ImageAlign,
            format!("![a](zettel:file/{FILE})\n"),
        ),
        (
            one(wrapped),
            MarkdownLoss::LongLines,
            "```\na\n```\n".to_owned(),
        ),
        (
            one(BlockContent::Html {
                height: Some(HtmlHeight::try_from(240).unwrap()),
                text: "<p>".to_owned(),
            }),
            MarkdownLoss::HtmlHeight,
            "```html preview\n<p>\n```\n".to_owned(),
        ),
        (
            one(unknown),
            MarkdownLoss::UnknownBlock,
            "a\\\nb\n".to_owned(),
        ),
        (
            page(vec![(0, paragraph("a")), (1, paragraph("b"))]),
            MarkdownLoss::Nesting,
            "a\n\nb\n".to_owned(),
        ),
        (
            one(numbered(Some(u32::MAX), "a")),
            MarkdownLoss::ListNumber,
            "999999999. a\n".to_owned(),
        ),
        (
            one(BlockContent::Table { rows: Vec::new() }),
            MarkdownLoss::TableLayout,
            "| |\n| --- |\n".to_owned(),
        ),
    ];
    for (blocks, loss, markdown) in cases {
        let rendered = render(&blocks, &names()).unwrap();
        assert_eq!(rendered.markdown, markdown);
        assert_eq!(rendered.lost, [loss].into(), "{markdown}");
    }
}

/// Every cell stays in its column, whatever is merged around it.
#[test]
fn a_merged_cell_leaves_empty_ones() {
    let data = |columns, rows, line: &str| cell(CellKind::Data, columns, rows, vec![text(line)]);
    let row = |cells| TableRow { cells };
    let rows = vec![
        row(vec![data(1, 3, "a"), data(2, 1, "b")]),
        row(vec![data(1, 1, "c"), data(1, 2, "d"), data(1, 1, "e")]),
        row(vec![data(1, 1, "f")]),
        row(vec![data(1, 1, "g")]),
    ];
    let rendered = render(&one(BlockContent::Table { rows }), &names()).unwrap();
    assert_eq!(
        rendered.markdown,
        "| a | b | | |\n| --- | --- | --- | --- |\n| | c | d | e |\n| | f | | |\n| g | | | |\n"
    );
    assert_eq!(rendered.lost, [MarkdownLoss::TableLayout].into());
}

#[test]
fn levels_below_the_deepest_are_flattened() {
    let markdown = format!("{} a", ">".repeat(40));
    let parsed = parse(&markdown).unwrap();
    assert_eq!(parsed.lost, [MarkdownLoss::Nesting].into());
    let indents: Vec<_> = parsed
        .blocks
        .iter()
        .map(|block| block.indent.get())
        .collect();
    assert_eq!(indents.len(), 40);
    assert!(indents.is_sorted());
    assert_eq!(indents.last(), Some(&32));
}
