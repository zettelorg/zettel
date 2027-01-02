//! Markdown in both directions, row by row.

use zettel_api::{
    BlockColor, BlockContent, CellKind, HeadingLevel, ImageAlign, Inline, Mark, TableRow, TodoState,
};
use zettel_doc::markdown::{self, Names, Places, RelativeAddress, render, render_at};

use crate::markdown_support::{
    assert_both_ways, bulleted, callout, cell, code, heading, line, names, numbered, one, page,
    parse, quote, read, table, todo, toggle,
};
use crate::support::{
    FILE, PAGE, USER, file_id, link, marked, page_id, paragraph, text, user_id, without_ids,
};

#[test]
fn paragraphs_headings_and_dividers() {
    assert_both_ways(
        &page(vec![
            (0, heading(HeadingLevel::One, "One")),
            (0, heading(HeadingLevel::Two, "Two #")),
            (0, heading(HeadingLevel::Three, "C#")),
            (0, paragraph("a")),
            (0, BlockContent::Divider),
            (0, BlockContent::Paragraph { text: Vec::new() }),
        ]),
        "# One\n\n## Two \\#\n\n### C#\n\na\n\n---\n\n<br>\n",
    );
    assert_both_ways(&[], "");
}

#[test]
fn lists_with_children() {
    assert_both_ways(
        &page(vec![
            (0, bulleted("a")),
            (1, bulleted("b")),
            (2, todo(TodoState::Open, "c")),
            (2, todo(TodoState::Done, "d")),
            (0, bulleted("e")),
            (1, paragraph("f")),
            (1, code(None, "g\n\nh")),
            (0, BlockContent::Bulleted { text: Vec::new() }),
            (1, paragraph("i")),
            (0, bulleted("j")),
        ]),
        "- a\n  - b\n    - [ ] c\n    - [x] d\n- e\n\n  f\n\n  ```\n  g\n\n  h\n  ```\n\n- <br>\n\n  i\n\n- j\n",
    );
}

#[test]
fn numbered_lists() {
    assert_both_ways(
        &page(vec![
            (0, numbered(Some(9), "a")),
            (0, numbered(None, "b")),
            (1, numbered(None, "c")),
            (1, numbered(Some(5), "d")),
            (1, numbered(Some(1), "e")),
            (0, numbered(None, "f")),
            (0, paragraph("g")),
            (0, numbered(None, "h")),
        ]),
        "9. a\n10. b\n    1. c\n\n    5) d\n\n    1. e\n11. f\n\ng\n\n1. h\n",
    );
}

#[test]
fn quotes_and_callouts() {
    let colors = [
        (BlockColor::Blue, "NOTE"),
        (BlockColor::Green, "TIP"),
        (BlockColor::Violet, "IMPORTANT"),
        (BlockColor::Amber, "WARNING"),
        (BlockColor::Rose, "CAUTION"),
    ];
    for (color, name) in colors {
        assert_both_ways(
            &one(callout(color, None, "a")),
            &format!("> [!{name}]\n> a\n"),
        );
    }
    assert_both_ways(
        &page(vec![
            (0, quote("a")),
            (1, paragraph("b")),
            (1, quote("c")),
            (1, bulleted("d")),
            (0, quote("e")),
            (0, callout(BlockColor::Blue, Some("💡"), "f")),
            (1, paragraph("g")),
        ]),
        "> a\n>\n> b\n>\n> > c\n>\n> - d\n\n> e\n\n> [!NOTE]\n> 💡<!-- icon --> f\n>\n> g\n",
    );
    // An emoji in front of the text is not an icon.
    let markdown = "> [!TIP]\n> 💡 a\n";
    assert_both_ways(&one(callout(BlockColor::Green, None, "💡 a")), markdown);
}

#[test]
fn toggles() {
    assert_both_ways(
        &page(vec![
            (0, toggle("a <b> *c*")),
            (1, paragraph("d")),
            (1, toggle("e")),
            (0, bulleted("f")),
            (1, toggle("g")),
            (2, paragraph("h")),
            (0, bulleted("i")),
        ]),
        "<details><summary>a &amp;lt;b&gt; \\*c\\*</summary>\n\nd\n\n<details><summary>e</summary>\n\n\
         </details>\n\n</details>\n\n- f\n\n  <details><summary>g</summary>\n\n  h\n\n  \
         </details>\n\n- i\n",
    );
    // In two lines, as people write it.
    let written = "<details>\n<summary>a</summary>\n\nb\n</details>\n\nc";
    let wanted = page(vec![
        (0, toggle("a")),
        (1, paragraph("b")),
        (0, paragraph("c")),
    ]);
    assert_eq!(read(written), without_ids(&wanted));
}

#[test]
fn code_blocks() {
    let cases = [
        (code(None, ""), "```\n```\n"),
        (code(None, "\n"), "```\n\n\n```\n"),
        (code(Some("c++"), "a\n  b\n"), "```c++\na\n  b\n\n```\n"),
        (code(None, "```\n````"), "`````\n```\n````\n`````\n"),
    ];
    for (content, markdown) in cases {
        assert_both_ways(&one(content), markdown);
    }
    let indented = parse("a\n\n    b\n    c").unwrap();
    assert_eq!(indented.blocks[1].content, code(None, "b\nc"));
    let unclosed = parse("```rust\na\n- b").unwrap();
    assert_eq!(unclosed.blocks[0].content, code(Some("rust"), "a\n- b"));
}

#[test]
fn tables() {
    assert_both_ways(
        &one(table(&[&["a", "b|c"], &["", "d"], &["`", "e"]])),
        "| a | b\\|c |\n| --- | --- |\n| | d |\n| \\` | e |\n",
    );
    let breaks = vec![text("a"), Inline::LineBreak, marked("b|c", &[Mark::Code])];
    let row = TableRow {
        cells: vec![cell(CellKind::Header, 1, 1, breaks)],
    };
    assert_both_ways(
        &one(BlockContent::Table { rows: vec![row] }),
        "| a<br>`b\\|c` |\n| --- |\n",
    );
}

/// The parser leaves out what is past the last column. We do not.
#[test]
fn cells_past_the_last_column_are_kept() {
    let blocks = read("> | a |\n> | --- |\n> | b | c `x\\|y` | *d* |\n> e | f\n");
    let BlockContent::Table { rows } = &blocks[1].content else {
        panic!("no table: {blocks:?}");
    };
    let widths: Vec<_> = rows.iter().map(|row| row.cells.len()).collect();
    assert_eq!(widths, [1, 3, 2]);
    let cells = &rows[1].cells;
    assert_eq!(cells[1].text, [text("c "), marked("x|y", &[Mark::Code])]);
    assert_eq!(cells[2].text, [marked("d", &[Mark::Italic])]);
    assert_eq!(rows[2].cells[1].text, [text("f")]);
}

#[test]
fn images_files_and_pages() {
    let image = |file_id, alt: &str| BlockContent::Image {
        file_id,
        alt: alt.to_owned(),
        width: None,
        align: ImageAlign::default(),
    };
    let file = |file_id, name: &str| BlockContent::File {
        file_id,
        name: name.to_owned(),
    };
    let to_file = link(&format!("zettel:file/{FILE}"));
    let to_page = link(&format!("zettel:page/{PAGE}"));
    let page_link = Inline::PageLink { page_id: page_id() };
    let cases = [
        (
            one(image(Some(file_id()), "a [b]")),
            format!("![a \\[b\\]](zettel:file/{FILE})\n"),
        ),
        (one(image(None, "a")), "![a]()\n".to_owned()),
        (
            one(file(Some(file_id()), "a_b.pdf")),
            format!("[a_b.pdf](zettel:file/{FILE})\n"),
        ),
        (one(file(None, "")), "[]()\n".to_owned()),
        // The same links as text.
        (
            line(vec![marked("a", std::slice::from_ref(&to_file))]),
            format!("[a](zettel:file/{FILE})<!-- -->\n"),
        ),
        (
            line(vec![text("a "), marked("b", &[to_file])]),
            format!("a [b](zettel:file/{FILE})\n"),
        ),
        (
            one(BlockContent::PageLink { page_id: page_id() }),
            format!("[Trip \\[2026\\]](zettel:page/{PAGE})\n"),
        ),
        (
            line(vec![page_link.clone()]),
            format!("[Trip \\[2026\\]](zettel:page/{PAGE})<!-- -->\n"),
        ),
        (
            line(vec![text("a "), page_link]),
            format!("a [Trip \\[2026\\]](zettel:page/{PAGE})\n"),
        ),
        // Text of the author's own on a link to a page.
        (
            line(vec![marked("a", &[to_page])]),
            format!("[a<!-- -->](zettel:page/{PAGE})\n"),
        ),
    ];
    for (blocks, markdown) in cases {
        assert_both_ways(&blocks, &markdown);
    }
}

/// Who may not see a page or a person does not learn what they are called.
#[test]
fn names_that_the_reader_may_not_see_are_not_written() {
    let mention = Inline::Mention {
        id: None,
        user_id: user_id(),
    };
    let link = Inline::PageLink { page_id: page_id() };
    let blocks = line(vec![mention, text(" "), link]);
    let markdown = format!("[@Ana_B](zettel:user/{USER}) [Trip \\[2026\\]](zettel:page/{PAGE})\n");
    assert_both_ways(&blocks, &markdown);
    let hidden = render(&blocks, &Names::default()).unwrap().markdown;
    let wanted = format!("[@Someone](zettel:user/{USER}) [Page](zettel:page/{PAGE})\n");
    assert_eq!(hidden, wanted);
    let read = markdown::parse(&hidden, &Names::default()).unwrap();
    assert_eq!(read.blocks, without_ids(&blocks));
}

#[test]
fn marks() {
    use Mark::{Bold, Code, Italic, Strike, Underline};
    let web = || link("https://example.org/a_(b)?c&d");
    let cases = [
        (vec![marked("a", &[Bold])], "**a**\n"),
        (vec![marked("a", &[Italic])], "_a_\n"),
        (vec![marked("a", &[Underline])], "<u>a</u>\n"),
        (vec![marked("a", &[Strike])], "~~a~~\n"),
        (vec![marked("a", &[Code])], "`a`\n"),
        (vec![marked("`a", &[Code])], "`` `a ``\n"),
        (
            vec![marked("a", &[web()]), marked("b", &[Bold, web()])],
            "[a**b**](https://example.org/a_\\(b\\)?c\\&d)\n",
        ),
        (
            vec![marked("a", &[Bold, Italic, Underline, Strike, Code])],
            "**_<u>~~`a`~~</u>_**\n",
        ),
        (
            vec![
                marked("a", &[Bold]),
                marked("b", &[Bold, Italic]),
                text("c"),
            ],
            "**a<!-- -->_b_**<!-- -->c\n",
        ),
        // This would define an address if the two characters were together.
        (
            vec![marked("a]: b", &[Code, link("https://example.org")])],
            "[`a]`<!-- -->`: b`](https://example.org)\n",
        ),
        // Inside words, and around white space, where a bare mark would do nothing.
        (
            vec![text("a"), marked("b", &[Bold]), text("c")],
            "a**b**c\n",
        ),
        (
            vec![text("a"), marked("b", &[Italic]), text("c")],
            "a<!-- -->_b_<!-- -->c\n",
        ),
        (
            vec![text("a"), marked(" b ", &[Bold]), text("c")],
            "a<!-- -->**&#32;b&#32;**<!-- -->c\n",
        ),
        (
            vec![text("a "), marked("b", &[Italic]), text(" c")],
            "a _b_ c\n",
        ),
    ];
    for (inlines, markdown) in cases {
        assert_both_ways(&line(inlines), markdown);
    }
}

#[test]
fn line_breaks() {
    let lines = |breaks: usize| vec![Inline::LineBreak; breaks];
    assert_both_ways(
        &line(vec![
            text("a"),
            Inline::LineBreak,
            text("# b"),
            Inline::LineBreak,
        ]),
        "a\\\n\\# b<br>\n",
    );
    assert_both_ways(&line(lines(0)), "<br>\n");
    assert_both_ways(&line(lines(1)), "<br><br>\n");
    assert_both_ways(&line(lines(2)), "<br><br><br>\n");
    let content = BlockContent::Heading {
        level: HeadingLevel::One,
        text: vec![text("a"), Inline::LineBreak, text("b")],
    };
    assert_both_ways(&one(content), "# a<br>b\n");
}

/// Nothing that somebody typed turns into something else.
#[test]
fn text_stays_text() {
    let cases = [
        ("# a", "\\# a\n"),
        ("- a", "\\- a\n"),
        ("+ a", "\\+ a\n"),
        ("1. a", "1\\. a\n"),
        ("12) a", "12\\) a\n"),
        ("1.5", "1\\.5\n"),
        ("> a", "\\> a\n"),
        ("---", "\\---\n"),
        ("```", "\\`\\`\\`\n"),
        ("| a |", "\\| a \\|\n"),
        ("[a]: b", "\\[a\\]: b\n"),
        ("[ ] a", "\\[ \\] a\n"),
        ("a_b _c_ d", "a_b \\_c\\_ d\n"),
        ("a * b", "a \\* b\n"),
        (
            "R&D &amp; &#35; & b &",
            "R&amp;D &amp;amp; &amp;#35; & b &amp;\n",
        ),
        (
            "<script>alert(1)</script>",
            "&lt;script>alert(1)&lt;/script>\n",
        ),
        ("a@b.c https://example.org", "a@b.c https://example.org\n"),
        ("    a  ", "&#32;   a &#32;\n"),
        ("\ta", "&#9;a\n"),
        ("Stop!", "Stop\\!\n"),
    ];
    for (line, markdown) in cases {
        assert_both_ways(&one(paragraph(line)), markdown);
    }
}

/// For Markdown that leaves Zettel. Nothing else of it changes, and no place means the address of Zettel.
#[test]
fn a_page_and_a_file_are_written_where_they_are() {
    let blocks = page(vec![
        (0, BlockContent::PageLink { page_id: page_id() }),
        (
            0,
            BlockContent::Paragraph {
                text: vec![
                    text("see "),
                    Inline::PageLink { page_id: page_id() },
                    marked(" here", &[link(&format!("zettel:page/{PAGE}"))]),
                    marked(" file", &[link(&format!("zettel:file/{FILE}"))]),
                ],
            },
        ),
        (
            0,
            BlockContent::Image {
                file_id: Some(file_id()),
                alt: "Map".to_owned(),
                width: None,
                align: ImageAlign::default(),
            },
        ),
        (
            0,
            BlockContent::File {
                file_id: Some(file_id()),
                name: "map.pdf".to_owned(),
            },
        ),
    ]);
    let names = crate::markdown_support::names();
    let places = Places {
        pages: [(
            page_id(),
            RelativeAddress::new(1, ["Trips", "Trip [2026].md"]),
        )]
        .into(),
        files: [(file_id(), RelativeAddress::new(0, ["Trip", "map (1).pdf"]))].into(),
    };
    let written = render_at(&blocks, &names, &places).unwrap();
    assert_eq!(
        written.markdown,
        "[Trip \\[2026\\]](../Trips/Trip%20%5B2026%5D.md)\n\n\
         see [Trip \\[2026\\]](../Trips/Trip%20%5B2026%5D.md)\
         [&#32;here<!-- -->](../Trips/Trip%20%5B2026%5D.md)[&#32;file](Trip/map%20%281%29.pdf)\n\n\
         ![Map](Trip/map%20%281%29.pdf)\n\n[map.pdf](Trip/map%20%281%29.pdf)\n"
    );
    let nowhere = render_at(&blocks, &names, &Places::default()).unwrap();
    assert_eq!(nowhere, render(&blocks, &names).unwrap());
    assert!(nowhere.markdown.contains(&format!("](zettel:page/{PAGE})")));
    assert!(nowhere.markdown.contains(&format!("](zettel:file/{FILE})")));
}

/// A name is only ever a name: it leads to no other folder, to no other site, and ends no link.
#[test]
fn a_relative_address_is_names_and_nothing_else() {
    let cases: [(usize, &[&str], &str); 8] = [
        (0, &["Plan.md"], "Plan.md"),
        (2, &["Work", "Plan 2.md"], "../../Work/Plan%202.md"),
        (0, &["..", "..", "etc"], "%2E%2E/%2E%2E/etc"),
        (0, &["."], "%2E"),
        (0, &["a/b", "c\\d"], "a%2Fb/c%5Cd"),
        (0, &["javascript:alert(1)"], "javascript%3Aalert%281%29"),
        (
            0,
            &["a](b) <c> \"d\" 'e'"],
            "a%5D%28b%29%20%3Cc%3E%20%22d%22%20%27e%27",
        ),
        (
            1,
            &["Café", "日本.png"],
            "../Caf%C3%A9/%E6%97%A5%E6%9C%AC.png",
        ),
    ];
    for (up, names, address) in cases {
        let made = RelativeAddress::new(up, names.iter().copied());
        assert_eq!(made.as_str(), address);
    }
}

#[test]
fn the_list_of_headings_is_a_name_alone_in_a_paragraph() {
    assert_both_ways(
        &page(vec![
            (0, BlockContent::Contents),
            (0, bulleted("a")),
            (1, BlockContent::Contents),
            (0, paragraph("[TOC]")),
            (0, paragraph("[TOC] b")),
        ]),
        "[TOC]\n\n- a\n\n  [TOC]\n\n\\[TOC\\]\n\n\\[TOC\\] b\n",
    );
    for other in ["[toc]", "[[_TOC_]]", "  [TOC]  "] {
        assert_eq!(read(other)[0].content, BlockContent::Contents, "{other}");
    }
    // Words of a line, and nothing else.
    for text in ["# [TOC]", "- [TOC]", "a [TOC]"] {
        let blocks = read(text);
        assert!(
            blocks
                .iter()
                .all(|block| block.content != BlockContent::Contents),
            "{text}"
        );
    }
}

#[test]
fn a_formula_is_code_between_two_signs_and_money_is_text() {
    let formula = |source: &str| marked(source, &[Mark::Math]);
    assert_both_ways(
        &line(vec![
            text("So "),
            formula("a_b^{2} < `"),
            text(", and "),
            marked("x", &[Mark::Bold, Mark::Math]),
            text("$5"),
        ]),
        "So $`` a_b^{2} < ` ``$, and **$`x`$**$5\n",
    );
    for money in ["5$ and $6", "a $b$ c", "US$"] {
        assert_both_ways(&one(paragraph(money)), &format!("{money}\n"));
    }
    // Code that stands between two signs is still code.
    assert_both_ways(
        &line(vec![text("$"), marked("x", &[Mark::Code]), text("$")]),
        "\\$<!-- -->`x`$\n",
    );
}

#[test]
fn a_formula_is_one_where_a_part_of_it_has_a_mark() {
    let pieces = line(vec![
        marked("\\frac{", &[Mark::Italic, Mark::Math]),
        marked("a", &[Mark::Bold, Mark::Italic, Mark::Math]),
        marked("}{b}", &[Mark::Italic, Mark::Math]),
    ]);
    let whole = line(vec![marked("\\frac{a}{b}", &[Mark::Italic, Mark::Math])]);
    let markdown = "_$`\\frac{a}{b}`$_\n";
    assert_eq!(render(&pieces, &names()).unwrap().markdown, markdown);
    assert_both_ways(&whole, markdown);
    // Two that touch are one as well, whoever wrote them.
    let two = line(vec![marked("ab", &[Mark::Math])]);
    assert_eq!(read("$`a`$**$`b`$**"), without_ids(&two));
}

#[test]
fn a_formula_of_several_lines_is_one_wherever_a_block_can_be() {
    let block = code(Some("math"), "a\n> b\n\\{c\\}");
    let block_without_a_sign = code(Some("math"), "a\n\\{c\\}");
    let has = |markdown: &str, block: &BlockContent| {
        let blocks = read(markdown);
        assert!(
            blocks.iter().any(|one| one.content == *block),
            "{markdown:?}: {blocks:?}"
        );
    };
    for (before, each) in [
        ("<details><summary>t</summary>\n\n", ""),
        ("- x\n\n", "  "),
        ("1. x\n   - y\n\n", "     "),
        ("> x\n>\n", "> "),
        ("> [!NOTE]\n> x\n>\n", "> "),
        ("> - x\n>\n", ">   "),
        ("- > x\n  >\n", "  > "),
    ] {
        let lines = ["$$", "a", "\\{c\\}", "$$"].map(|line| format!("{each}{line}\n"));
        let end = if before.starts_with('<') {
            "\n</details>\n"
        } else {
            ""
        };
        has(
            &format!("{before}{}{end}", lines.concat()),
            &block_without_a_sign,
        );
    }
    // What stands for a quote ends the paragraph, so no formula has it.
    assert!(
        read("$$\na\n> b\n$$\n")
            .iter()
            .all(|one| one.content != block)
    );
}

#[test]
fn a_formula_as_a_block_is_code_in_a_language() {
    let block = code(Some("math"), "a\nb");
    assert_both_ways(&one(block.clone()), "```math\na\nb\n```\n");
    let only = |markdown: &str| read(markdown).remove(0).content;
    assert_eq!(only("$$\na\nb\n$$\n"), block);
    assert_eq!(only("$$x^2$$"), code(Some("math"), "x^2"));
    assert_both_ways(&one(paragraph("$$x$$")), "\\$$x$$\n");
    assert_eq!(only("$$x$$ is $$y$$"), paragraph("$$x$$ is $$y$$"));
}
