//! Which markup becomes which block.

use anyhow::Result;
use serde_json::json;
use zettel_import::{
    Block, CalloutTone, CellKind, Color, HeadingLevel, ImageAlign, ImageSource, ImageWidth, Inline,
    Mark, Marks, Numbering, TaskState, TextKind, Warning,
};

use crate::support::{
    block, blocks, convert, convert_page, export, id, marked, note, page, paragraph, plain,
    warnings,
};

fn formatting(marks: &[Mark]) -> Marks {
    marks.iter().copied().collect()
}

#[test]
fn the_exported_title_is_dropped_but_other_headings_stay() -> Result<()> {
    assert_eq!(blocks("<p>Body</p>")?, [paragraph("Body")]);
    let other = page("Something else", "<p>x</p>");
    assert_eq!(
        convert_page(&other)?.document.plain_text(),
        "Something else\nx",
        "a heading that does not repeat the title is content"
    );
    Ok(())
}

#[test]
fn paragraphs_collapse_whitespace_and_keep_breaks() -> Result<()> {
    assert_eq!(
        blocks("<p>one\n   two<br>three <br></p>\n<p>&nbsp;</p>\n<p></p>  <p>a&nbsp;b</p>")?,
        [
            Block::Text(zettel_import::TextBlock {
                kind: TextKind::Paragraph,
                line: vec![plain("one two"), Inline::HardBreak, plain("three")],
                children: Vec::new(),
            }),
            paragraph(""),
            paragraph(""),
            paragraph("a\u{A0}b"),
        ]
    );
    Ok(())
}

#[test]
fn headings_have_six_levels() -> Result<()> {
    let html: String = (1..=6).map(|n| format!("<h{n}>H{n}</h{n}>")).collect();
    let levels = [
        HeadingLevel::One,
        HeadingLevel::Two,
        HeadingLevel::Three,
        HeadingLevel::Four,
        HeadingLevel::Five,
        HeadingLevel::Six,
    ];
    let expected: Vec<Block> = levels
        .into_iter()
        .zip(1..)
        .map(|(level, n)| block(TextKind::Heading(level), &format!("H{n}"), Vec::new()))
        .collect();
    assert_eq!(blocks(&html)?, expected);
    Ok(())
}

#[test]
fn inline_marks_nest_and_merge() -> Result<()> {
    let blocks = blocks(
        "<p>a<strong>b<em>c</em></strong><u>d</u><s>e</s><code>f</code><b>g</b><strong>h</strong>\
         </p>",
    )?;
    let [Block::Text(text)] = blocks.as_slice() else {
        anyhow::bail!("{blocks:?}");
    };
    assert_eq!(
        text.line,
        [
            plain("a"),
            marked("b", formatting(&[Mark::Bold])),
            marked("c", formatting(&[Mark::Bold, Mark::Italic])),
            marked("d", formatting(&[Mark::Underline])),
            marked("e", formatting(&[Mark::Strike])),
            marked("f", formatting(&[Mark::Code])),
            marked("gh", formatting(&[Mark::Bold])),
        ]
    );
    Ok(())
}

#[test]
fn colours_come_from_inline_css() -> Result<()> {
    let blocks = blocks(
        "<p><span style=\"color:hsl(0, 100%, 50%);\">r<span style=\"background-color:#00f\">b\
         </span></span></p>",
    )?;
    let red = Mark::Color(Color {
        red: 255,
        green: 0,
        blue: 0,
    });
    let on_blue = Mark::Background(Color {
        red: 0,
        green: 0,
        blue: 255,
    });
    let [Block::Text(text)] = blocks.as_slice() else {
        anyhow::bail!("{blocks:?}");
    };
    assert_eq!(
        text.line,
        [
            marked("r", formatting(&[red])),
            marked("b", formatting(&[red, on_blue])),
        ]
    );
    Ok(())
}

#[test]
fn lists_nest_and_mix() -> Result<()> {
    let numbered = |numbering, text| block(TextKind::Numbered(numbering), text, Vec::new());
    assert_eq!(
        blocks(
            "<ul><li>a<ol start=\"3\"><li>x</li><li>y</li></ol></li><li><p>b</p><p>more</p></li>\
             </ul>"
        )?,
        [
            block(
                TextKind::Bulleted,
                "a",
                vec![
                    numbered(Numbering::StartAt(3), "x"),
                    numbered(Numbering::Continue, "y"),
                ]
            ),
            block(TextKind::Bulleted, "b", vec![paragraph("more")]),
        ]
    );
    // Invalid, but seen in pasted content: the nested list is a sibling of its item.
    assert_eq!(
        blocks("<ul><li>a</li><ul><li>b</li></ul></ul>")?,
        [block(
            TextKind::Bulleted,
            "a",
            vec![block(TextKind::Bulleted, "b", Vec::new())]
        )]
    );
    Ok(())
}

const TODO: &str = "<ul class=\"todo-list\">\
    <li><label class=\"todo-list__label\"><input type=\"checkbox\" disabled=\"disabled\">\
    <span class=\"todo-list__label__description\">open</span></label>\
    <ul class=\"todo-list\"><li><label class=\"todo-list__label\"><input type=\"checkbox\" \
    checked=\"checked\" disabled=\"disabled\"><span class=\"todo-list__label__description\">done\
    </span></label></li></ul></li></ul>";

#[test]
fn todo_items_have_their_own_state() -> Result<()> {
    let done = block(TextKind::ToDo(TaskState::Done), "done", Vec::new());
    assert_eq!(
        blocks(TODO)?,
        [block(TextKind::ToDo(TaskState::Open), "open", vec![done])],
        "the nested item's tick must not leak into its parent"
    );
    Ok(())
}

#[test]
fn other_todo_states_are_kept_by_name() -> Result<()> {
    let note = convert(
        "<ul class=\"todo-list\"><li data-trilium-task-state=\"doing\"><label><input \
         type=\"checkbox\"><span>x</span></label></li></ul>",
    )?;
    let state = "doing".to_owned();
    assert_eq!(
        note.document.blocks,
        [block(
            TextKind::ToDo(TaskState::Custom(state.clone())),
            "x",
            Vec::new()
        )]
    );
    assert_eq!(warnings(&note), [Warning::CustomTaskState { state }]);
    Ok(())
}

#[test]
fn quotes_callouts_and_toggles_hold_blocks() -> Result<()> {
    assert_eq!(
        blocks("<blockquote><p>a</p><ul><li>b</li></ul></blockquote>")?,
        [block(
            TextKind::Quote,
            "a",
            vec![block(TextKind::Bulleted, "b", Vec::new())]
        )]
    );
    for (class, tone) in [
        ("note", CalloutTone::Note),
        ("tip", CalloutTone::Tip),
        ("important", CalloutTone::Important),
        ("warning", CalloutTone::Warning),
        ("caution", CalloutTone::Caution),
    ] {
        let html = format!("<aside class=\"admonition {class}\"><h2>T</h2><p>a</p></aside>");
        let heading = block(TextKind::Heading(HeadingLevel::Two), "T", Vec::new());
        assert_eq!(
            blocks(&html)?,
            [block(
                TextKind::Callout(tone),
                "",
                vec![heading, paragraph("a")]
            )]
        );
    }
    assert_eq!(
        blocks(
            "<details class=\"trilium-collapsible\"><summary>More</summary><div><p>a</p>\
             <details><summary>Inner</summary>b</details></div></details>"
        )?,
        [block(
            TextKind::Toggle,
            "More",
            vec![
                paragraph("a"),
                block(TextKind::Toggle, "Inner", vec![paragraph("b")])
            ]
        )]
    );
    Ok(())
}

#[test]
fn code_blocks_are_verbatim() -> Result<()> {
    let blocks = blocks(
        "<pre><code class=\"language-text-x-python\">if a &lt; b:\n    <b>pass</b>\n</code></pre>\
         <pre>plain</pre><hr>",
    )?;
    let [Block::Code(python), Block::Code(plain), Block::Divider] = blocks.as_slice() else {
        anyhow::bail!("{blocks:?}");
    };
    assert_eq!(python.text, "if a < b:\n    pass\n");
    assert_eq!(python.language.as_ref().map(|l| l.as_str()), Some("python"));
    assert_eq!((plain.text.as_str(), &plain.language), ("plain", &None));
    Ok(())
}

#[test]
fn tables_keep_headers_spans_and_caption() -> Result<()> {
    let blocks = blocks(
        "<figure class=\"table\"><table><thead><tr><th colspan=\"2\">H</th></tr></thead><tbody>\
         <tr><td rowspan=\"0\"><p>a</p><p>b</p></td><td>c</td></tr></tbody></table>\
         <figcaption>Cap</figcaption></figure>",
    )?;
    let [Block::Table(table)] = blocks.as_slice() else {
        anyhow::bail!("{blocks:?}");
    };
    assert_eq!(table.caption, [plain("Cap")]);
    let shape: Vec<Vec<_>> = table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| (cell.kind, cell.columns, cell.rows, cell.blocks.clone()))
                .collect()
        })
        .collect();
    assert_eq!(
        shape,
        [
            vec![(CellKind::Header, 2, 1, vec![paragraph("H")])],
            vec![
                (CellKind::Data, 1, 1, vec![paragraph("a"), paragraph("b")]),
                (CellKind::Data, 1, 1, vec![paragraph("c")]),
            ],
        ]
    );
    Ok(())
}

#[test]
fn an_image_splits_the_paragraph_around_it() -> Result<()> {
    let blocks = blocks(
        "<p>a <img src=\"Home_photo.png\" alt=\"Alt\"> b</p>\
         <figure class=\"image image_resized\" style=\"width:33.5%;\"><a href=\"https://x.example\">\
         <img src=\"Home_photo.png\" width=\"900\"></a><figcaption>Cap</figcaption></figure>",
    )?;
    let [first, Block::Image(inline), second, Block::Image(figure)] = blocks.as_slice() else {
        anyhow::bail!("{blocks:?}");
    };
    assert_eq!([first, second], [&paragraph("a"), &paragraph("b")]);
    assert_eq!((inline.alt.as_str(), inline.width), ("Alt", None));
    assert_eq!(figure.caption, [plain("Cap")]);
    assert_eq!(figure.width, Some(ImageWidth::Percent(33)));
    assert!(figure.link.is_some());
    let ImageSource::Archive(file) = &figure.source else {
        anyhow::bail!("{figure:?}");
    };
    assert_eq!(file.entry.as_str(), "Top/Home_photo.png");
    Ok(())
}

#[test]
fn an_image_stands_on_the_side_that_was_chosen_for_it() -> Result<()> {
    for (class, expected) in [
        ("image", None),
        ("image image-style-block-align-left", Some(ImageAlign::Left)),
        ("image image-style-align-center", Some(ImageAlign::Center)),
        (
            "image image-style-block-align-right",
            Some(ImageAlign::Right),
        ),
        ("image image-style-align-left", Some(ImageAlign::Left)),
        ("image image-style-align-right", Some(ImageAlign::Right)),
        ("image image-style-side", Some(ImageAlign::Right)),
    ] {
        let of_figure = format!("<figure class=\"{class}\"><img src=\"Home_photo.png\"></figure>");
        let of_image = format!("<p><img class=\"{class}\" src=\"Home_photo.png\"></p>");
        for html in [of_figure, of_image] {
            let blocks = blocks(&html)?;
            let [Block::Image(image)] = blocks.as_slice() else {
                anyhow::bail!("{html}: {blocks:?}");
            };
            assert_eq!(image.align, expected, "{html}");
        }
    }
    Ok(())
}

/// As one they would be another formula, or none that can be drawn.
#[test]
fn two_formulas_side_by_side_are_two() -> Result<()> {
    let formula = |source: &str| format!("<span class=\"math-tex\">\\({source}\\)</span>");
    let two = formula("\\alpha") + &formula("x");
    for (html, expected) in [
        (format!("<p>{two}</p>"), "\\(\\alpha\\) \\(x\\)"),
        (
            format!("<p>{}<strong>{}</strong>y</p>", formula("a"), formula("b")),
            "\\(a\\) \\(b\\)y",
        ),
    ] {
        let note = convert(&html)?;
        assert_eq!(note.document.plain_text(), expected);
        let [Block::Text(text)] = note.document.blocks.as_slice() else {
            anyhow::bail!("{html}");
        };
        let formulas = text
            .line
            .iter()
            .filter(|it| matches!(it, Inline::Text(run) if run.marks.contains(Mark::Math)));
        assert_eq!(formulas.count(), 2, "{html}");
    }
    Ok(())
}

#[test]
fn unknown_markup_keeps_its_text_and_warns() -> Result<()> {
    let note = convert(
        "<p>H<sub>2</sub>O <blink>hey</blink> <span class=\"math-tex\">\\(x^2\\)</span></p>\
         <aside class=\"admonition odd\"><p>c</p></aside>\
         <aside style=\"float:right\"><p>side</p></aside>\
         <div class=\"trilium-multicolumn-layout\"><div>l</div><div>r</div></div>\
         <dl><dt>t</dt><dd>d</dd></dl>",
    )?;
    assert_eq!(
        note.document.plain_text(),
        "H2O hey \\(x^2\\)\nc\nside\nl\nr\nt\nd"
    );
    let found = warnings(&note);
    for expected in [
        Warning::FormattingLost {
            formatting: "sub".to_owned(),
        },
        Warning::UnsupportedElement {
            element: "blink".to_owned(),
        },
        Warning::UnknownCallout {
            class: "admonition odd".to_owned(),
        },
        Warning::UnsupportedElement {
            element: "aside".to_owned(),
        },
        Warning::LayoutLost {
            layout: "trilium-multicolumn-layout".to_owned(),
        },
        Warning::UnsupportedElement {
            element: "dl".to_owned(),
        },
    ] {
        assert!(found.contains(&expected), "{expected:?} not in {found:?}");
    }
    Ok(())
}

#[test]
fn scripts_and_styles_are_removed_and_reported() -> Result<()> {
    let note =
        convert("<p>a</p><script>alert(1)</script><style>p{}</style><p onclick=\"x\">b</p>")?;
    assert_eq!(note.document.blocks, [paragraph("a"), paragraph("b")]);
    let removed = |element: &str| Warning::ActiveContentRemoved {
        element: element.to_owned(),
    };
    assert_eq!(warnings(&note), [removed("script"), removed("style")]);
    Ok(())
}

#[test]
fn footnotes_become_a_numbered_list() -> Result<()> {
    let note = convert(
        "<p>Fact<span class=\"footnote-reference\" id=\"fnref1\"><sup><a href=\"#fn1\">[1]</a>\
         </sup></span></p><ol class=\"footnote-section footnotes\"><li class=\"footnote-item\" \
         id=\"fn1\"><span class=\"footnote-back-link\"><sup><strong><a href=\"#fnref1\">^</a>\
         </strong></sup></span><div class=\"footnote-content\"><p>Source</p></div></li></ol>",
    )?;
    assert_eq!(
        note.document.blocks,
        [
            paragraph("Fact[1]"),
            block(
                TextKind::Numbered(Numbering::StartAt(1)),
                "Source",
                Vec::new()
            ),
        ]
    );
    Ok(())
}

#[test]
fn a_title_too_long_for_the_page_stays_in_the_text() -> Result<()> {
    let title = "long ".repeat(200);
    let owner = note("a", &title, "text", "text/html", "A.html");
    let body = page(&title, "<p>x</p>");
    let mut export = export(&json!([owner]), &[("A.html", body.as_bytes())])?;
    let text = export.convert(&id("a")?)?.document.plain_text();
    assert_eq!(text, format!("{}\nx", title.trim()));
    Ok(())
}
