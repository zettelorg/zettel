//! Things that are easy to lose without anybody noticing, one by one.

use anyhow::Result;
use zettel_import::{
    Block, ConvertedNote, ImageSource, LinkTarget, LossKind, MAX_NESTING, TaskState, TextKind,
    UnresolvedReason, Warning,
};

use crate::support::{block, blocks, convert, id, only_run, paragraph, target, warnings};

#[test]
fn an_included_note_as_the_current_editor_writes_it() -> Result<()> {
    let note = convert(
        "<p>a</p><figure class=\"include-note\" data-note-id=\"child\" \
         data-box-size=\"resizable\">&nbsp;</figure><p>b</p>",
    )?;
    let [first, link, last] = note.document.blocks.as_slice() else {
        anyhow::bail!("{:?}", note.document);
    };
    assert_eq!([first, last], [&paragraph("a"), &paragraph("b")]);
    let run = only_run(std::slice::from_ref(link))?;
    assert_eq!(run.text, "Child");
    assert!(matches!(target(run), Some(LinkTarget::Note { note, .. }) if *note == id("child")?));
    Ok(())
}

#[test]
fn link_previews_show_the_title_of_the_page() -> Result<()> {
    for element in [
        "section class=\"link-embed\"",
        "span class=\"link-mention\"",
    ] {
        let tag = element.split(' ').next().unwrap_or_default();
        let note = convert(&format!(
            "<{element} data-url=\"https://a.example/\" data-embed-type=\"opengraph\" \
             data-title=\"A &amp; B\">&nbsp;</{tag}>"
        ))?;
        let run = only_run(&note.document.blocks)?;
        assert_eq!(run.text, "A & B", "{element}");
        assert!(matches!(target(run), Some(LinkTarget::External(_))));
    }
    Ok(())
}

#[test]
fn image_addresses_are_not_encoded() -> Result<()> {
    // The exporter writes `50% done #1?.png` as it is into an image, but encodes it in a link.
    let note = crate::support::convert_with_attachment(
        "50% done #1?.png",
        "<img src=\"50% done #1?.png\"><a href=\"50%25%20done%20%231%3F.png\">x</a>",
    )?;
    let [Block::Image(image), text] = note.document.blocks.as_slice() else {
        anyhow::bail!("{:?}", note.document);
    };
    assert!(matches!(image.source, ImageSource::Archive(_)));
    let run = only_run(std::slice::from_ref(text))?;
    assert!(matches!(target(run), Some(LinkTarget::File(_))));
    Ok(())
}

#[test]
fn a_link_into_another_page_says_that_the_place_is_lost() -> Result<()> {
    for href in [
        "Home/50%25%20done.html?bookmark=spot",
        "#root/top/home/child?bookmark=spot",
    ] {
        let note = convert(&format!("<a href=\"{href}\">x</a>"))?;
        assert!(target(only_run(&note.document.blocks)?).is_some());
        assert_eq!(warnings(&note), [Warning::AnchorLost], "{href}");
    }
    Ok(())
}

#[test]
fn an_empty_address_is_not_the_folder_around_the_note() -> Result<()> {
    assert_eq!(
        convert("<a href=\"\">x</a>")?.document.blocks,
        [paragraph("x")]
    );
    Ok(())
}

/// Web pages are full of these, and nobody has ever seen anything there.
#[test]
fn what_shows_nothing_is_no_loss() -> Result<()> {
    for html in [
        "<p><a href=\"https://example.org\">site<svg aria-hidden=\"true\" focusable=\"false\" viewBox=\"0 0 16 16\">\
         <path d=\"M0 0h1\"></path></svg></a></p>",
        "<p>a<svg role=\"none\"><path d=\"M1\"/></svg></p>",
        "<p>a<svg role=\"presentation\"><style>.a{}</style><g><circle r=1 /></g></svg></p>",
        "<p>a<svg>\n<use href=\"#sign\"></use> <use xlink:href=\"#other\"/></svg></p>",
        "<img src=\"\"><img><img alt=\" \" src=\" \">",
        "<pre>a<img></pre>",
        "<p><a href=\"#/\">u</a> <a href=\"#\">v</a> <a href=\"\">w</a></p>",
    ] {
        let note = convert(html)?;
        assert_eq!(warnings(&note), [], "{html}");
        assert_eq!(losses(&note), [], "{html}");
        assert_eq!(note.unresolved_links.total(), 0, "{html}");
    }
    Ok(())
}

/// Whatever is not certain to be one of those is reported, and once.
#[test]
fn a_drawing_that_can_be_somebodys_is_reported_once() -> Result<()> {
    for html in [
        "<svg viewBox=\"0 0 1 1\"><g><path d=\"M0 0h1\"/></g><svg><rect/></svg></svg>",
        "<svg></svg>",
        "<svg aria-hidden=\"false\"><use href=\"#a\"/><path/></svg>",
        "<svg aria-hidden=\"true\"><image href=\"photo.png\"/></svg>",
        "<canvas></canvas>",
    ] {
        let note = convert(html)?;
        assert_eq!(warnings(&note), [Warning::DrawingRemoved], "{html}");
        assert_eq!(losses(&note), [(LossKind::Images, 1)], "{html}");
    }
    // The words in it stay, and what is no part of it is reported by itself.
    let note = convert(
        "<svg aria-hidden=true><text>two</text><foreignObject><x-y>three</x-y></foreignObject></svg>",
    )?;
    assert!(note.document.plain_text().contains("two"));
    let element = "x-y".to_owned();
    assert_eq!(warnings(&note), [Warning::UnsupportedElement { element }]);
    Ok(())
}

#[test]
fn an_image_with_an_address_or_words_is_one() -> Result<()> {
    for (html, address) in [
        ("<img src=\"gone.png\">", "gone.png"),
        ("<img src=\"#\">", "#"),
        ("<img src=\"\" alt=\"me\">", ""),
        ("<img data-src=\"late.png\">", "late.png"),
        ("<img data-srcset=\"a.png 1x, b.png 2x\">", "b.png"),
    ] {
        let address = address.to_owned();
        assert_eq!(
            warnings(&convert(html)?),
            [Warning::MissingImage { address }],
            "{html}"
        );
    }
    let late = blocks("<img src=\"\" data-src=\"Home_photo.png\">")?;
    assert!(matches!(late.as_slice(), [Block::Image(_)]));
    Ok(())
}

#[test]
fn links_without_text_show_their_address() -> Result<()> {
    let note = convert(
        "<p>a<a href=\"https://x.example/\"></a>b</p><p><a href=\"1_plan.pdf\"> </a></p>\
         <p><a href=\"#root/gone1/gone2\"></a></p><p><a href=\"Home/50%25%20done.html\"></a></p>",
    )?;
    assert_eq!(
        note.document.plain_text(),
        "a https://x.example/ b\nplan.pdf\n#root/gone1/gone2\nChild"
    );
    // An image is content enough.
    let linked = blocks("<a href=\"https://x.example/\"><img src=\"Home_photo.png\"></a>")?;
    assert!(matches!(linked.as_slice(), [Block::Image(image)] if image.link.is_some()));
    Ok(())
}

#[test]
fn hidden_text_is_mentioned() -> Result<()> {
    let note = convert("<p>a<!-- one --></p><![CDATA[two]]><pre>b<!--three--></pre><!---->")?;
    let texts: Vec<_> = warnings(&note).iter().map(Warning::to_string).collect();
    assert_eq!(
        texts,
        [
            "the hidden text `[CDATA[two]]` was removed",
            "the hidden text `one` was removed",
            "the hidden text `three` was removed"
        ]
    );
    Ok(())
}

#[test]
fn code_keeps_its_lines_and_reports_the_rest() -> Result<()> {
    let note = convert(
        "<pre><div>one</div><div>two<br>three</div><p>four</p><img src=\"Home_photo.png\">\
         <a href=\"https://x.example/\">five</a><script>no</script></pre>",
    )?;
    let [Block::Code(code), Block::Image(_), link] = note.document.blocks.as_slice() else {
        anyhow::bail!("{:?}", note.document);
    };
    assert_eq!(code.text, "one\ntwo\nthree\nfour\nfive");
    assert_eq!(
        only_run(std::slice::from_ref(link))?.text,
        "https://x.example/"
    );
    assert_eq!(
        warnings(&note),
        [
            Warning::FormattingLost {
                formatting: "image in code".to_owned()
            },
            Warning::ActiveContentRemoved {
                element: "script".to_owned()
            },
            Warning::LinkInCode,
        ]
    );
    Ok(())
}

#[test]
fn a_second_checkbox_is_reported() -> Result<()> {
    let note =
        convert("<ul><li><input type=\"checkbox\" checked>a <input type=\"checkbox\">b</li></ul>")?;
    assert_eq!(
        note.document.blocks,
        [block(TextKind::ToDo(TaskState::Done), "a b", Vec::new())]
    );
    assert_eq!(warnings(&note), [Warning::CheckboxLost]);
    Ok(())
}

#[test]
fn links_and_images_of_skipped_notes_do_not_pretend_to_work() -> Result<()> {
    for html in [
        "<a href=\"Sketch.json\">see</a>",
        "<img src=\"api/images/sketch/Sketch.svg\" alt=\"see\">",
        "<figure class=\"include-note\" data-note-id=\"sketch\"></figure>",
    ] {
        let note = convert(html)?;
        let run = only_run(&note.document.blocks)?;
        assert!(["see", "Sketch"].contains(&run.text.as_str()), "{html}");
        assert_eq!(target(run), None, "{html}");
        let reasons: Vec<_> = note
            .unresolved_links
            .items
            .iter()
            .map(|l| l.reason)
            .collect();
        assert_eq!(reasons, [UnresolvedReason::TargetSkipped], "{html}");
    }
    Ok(())
}

#[test]
fn a_large_pasted_photo_does_not_flatten_the_note() -> Result<()> {
    let photo = "/9j/4AAQSk+Z".repeat(500_000);
    let html = format!(
        "<h2>T</h2><img src=\"data:image/jpeg;base64,{photo}==\" alt=\"me\">\
         <pre>;base64,{photo}</pre>"
    );
    let blocks = blocks(&html)?;
    let [Block::Text(_), Block::Image(image), Block::Code(code)] = blocks.as_slice() else {
        anyhow::bail!("{} blocks", blocks.len());
    };
    let ImageSource::Embedded(embedded) = &image.source else {
        anyhow::bail!("not embedded");
    };
    assert!(embedded.base64() == format!("{photo}=="));
    assert!(code.text == format!(";base64,{photo}"));
    Ok(())
}

#[test]
fn an_embedded_svg_is_not_an_image() -> Result<()> {
    let note = convert("<img src=\"data:image/svg+xml;base64,PHN2Zz4=\" alt=\"logo\">")?;
    assert_eq!(note.document.blocks, [paragraph("logo")]);
    assert!(matches!(
        warnings(&note).as_slice(),
        [Warning::MissingImage { .. }]
    ));
    Ok(())
}

#[test]
fn blocks_nest_only_so_deep() -> Result<()> {
    let level = |n: usize| format!("<blockquote><p>q{n}</p>");
    let html: String = (1..=60).map(level).collect();
    let note = convert(&html)?;
    assert_eq!(
        warnings(&note),
        [Warning::NestingFlattened],
        "{:?}",
        note.warnings
    );
    let expected: Vec<_> = (1..=60).map(|n| format!("q{n}")).collect();
    assert_eq!(note.document.plain_text(), expected.join("\n"));
    let mut depth = 0;
    let mut blocks = note.document.blocks.as_slice();
    while let Some(Block::Text(text)) = blocks.first() {
        depth += 1;
        blocks = &text.children;
    }
    assert_eq!(depth, MAX_NESTING);
    Ok(())
}

#[test]
fn paragraph_layout_is_reported_and_trailing_filler_is_not_text() -> Result<()> {
    let note = convert(
        "<p style=\"margin-left:40px;\">a&nbsp;&nbsp;</p><h2 style=\"text-align:center;\">b</h2>",
    )?;
    assert_eq!(note.document.plain_text(), "a\nb");
    let lost = |formatting: &str| Warning::FormattingLost {
        formatting: formatting.to_owned(),
    };
    assert_eq!(warnings(&note), [lost("margin-left"), lost("text-align")]);
    Ok(())
}

#[test]
fn a_photo_wrapped_into_lines_does_not_flatten_the_note() -> Result<()> {
    let line = "/9j/4AAQSk+Z".repeat(6);
    let wrapped = format!("{line}\r\n").repeat(40_000);
    // The note also has a character that the crate would have liked to use itself.
    let html = format!(
        "<h2>T</h2><p>\u{E000} icon</p><img src=\"data:image/jpeg;base64,{wrapped}==\" alt=\"me\">"
    );
    let blocks = blocks(&html)?;
    let [Block::Text(_), text, Block::Image(image)] = blocks.as_slice() else {
        anyhow::bail!("{} blocks", blocks.len());
    };
    assert_eq!(text, &paragraph("\u{E000} icon"));
    let ImageSource::Embedded(embedded) = &image.source else {
        anyhow::bail!("not embedded");
    };
    assert!(embedded.base64() == format!("{}==", line.repeat(40_000)));
    Ok(())
}

#[test]
fn embedded_content_is_never_written_as_text() -> Result<()> {
    let data = format!("data:image/png;base64,{}", "AAAA".repeat(50_000));
    let deep = "<div>".repeat(200);
    for html in [
        format!("<a href=\"{data}\"></a>x"),
        format!("<iframe src=\"{data}\"></iframe>x"),
        format!("<section data-url=\"{data}\"></section>x"),
        format!("{deep}<img src=\"{data}\" alt=\"\"><a href=\"{data}\">x</a>"),
    ] {
        assert_eq!(convert(&html)?.document.plain_text(), "x");
    }
    Ok(())
}

#[test]
fn what_is_missing_is_counted_apart_from_the_warnings() -> Result<()> {
    let odd: String = (0..300).map(|n| format!("<x{n}>t</x{n}>")).collect();
    let note = convert(&format!(
        "{odd}<img src=\"no1.png\"><img src=\"no2.png\"><!--a--><p>b</p>"
    ))?;
    let odd = note.warnings.iter();
    let odd = odd.filter(|it| matches!(it.warning, Warning::UnsupportedElement { .. }));
    assert_eq!(odd.map(|it| it.count).sum::<usize>(), 300);
    assert_eq!(
        losses(&note),
        [(LossKind::Images, 2), (LossKind::HiddenText, 1)]
    );
    assert_eq!(losses(&convert("<p>fine</p>")?), []);
    Ok(())
}

/// What a conversion lost, apart from the one attachment that the fixture always lacks.
fn losses(note: &ConvertedNote) -> Vec<(LossKind, usize)> {
    let mut losses: Vec<_> = note.losses.iter().map(|l| (l.kind, l.count)).collect();
    assert_eq!(losses.pop(), Some((LossKind::Attachments, 1)));
    losses
}

#[test]
fn every_kind_of_lost_content_is_counted() -> Result<()> {
    let data = |mime: &str| format!("data:{mime};base64,{}", "AAAA".repeat(100));
    let (video, pdf, svg) = (
        data("video/mp4"),
        data("application/pdf"),
        data("image/svg+xml"),
    );
    for (html, kind, count) in [
        (
            format!("<video src=\"{video}\"></video>"),
            LossKind::EmbeddedFiles,
            1,
        ),
        (
            format!("<video><source src=\"{video}\"></video><a href=\"{pdf}\">x</a>"),
            LossKind::EmbeddedFiles,
            2,
        ),
        (
            format!("<object data=\"{pdf}\"></object>"),
            LossKind::EmbeddedFiles,
            1,
        ),
        (
            format!("<pre><a href=\"{pdf}\">x</a></pre>"),
            LossKind::EmbeddedFiles,
            1,
        ),
        (format!("<img src=\"{svg}\">"), LossKind::Images, 1),
        (
            "<svg><path d=\"M0\"/></svg>".to_owned(),
            LossKind::Images,
            1,
        ),
        (
            "<a href=\"gone.pdf\">x</a>".to_owned(),
            LossKind::LinkedFiles,
            1,
        ),
        (
            "<a href=\"api/attachments/nobody/download\">x</a>".to_owned(),
            LossKind::LinkedFiles,
            1,
        ),
        (
            "<input type=checkbox checked>".to_owned(),
            LossKind::FormValues,
            1,
        ),
        (
            "<a href=\"javascript:x()\">x</a>".to_owned(),
            LossKind::Addresses,
            1,
        ),
        ("<script>x</script>".to_owned(), LossKind::ActiveContent, 1),
    ] {
        assert_eq!(losses(&convert(&html)?), [(kind, count)], "{html:.80}");
    }
    Ok(())
}

#[test]
fn typed_values_stay_as_text() -> Result<()> {
    let note = convert(
        "<p>Name <input value=\"Ada L.\"> age <input type=number value=36></p>\
         <textarea>notes</textarea><pre>a <input value=b></pre>",
    )?;
    assert_eq!(note.document.plain_text(), "Name Ada L. age 36\nnotes\na b");
    assert_eq!(losses(&note), []);
    Ok(())
}

#[test]
fn the_fallback_counts_what_it_leaves_out() -> Result<()> {
    let deep = "<div>".repeat(200);
    let note = convert(&format!(
        "{deep}<video src=\"data:video/mp4;base64,AAAA\"></video><input value=typed>\
         <img src=\"data:image/png;base64,AAAA\" alt=me>"
    ))?;
    assert_eq!(note.document.plain_text(), "typed\nme".replace('\n', " "));
    assert_eq!(
        losses(&note),
        [(LossKind::Structure, 1), (LossKind::EmbeddedFiles, 2)]
    );
    let header = "data:video/mp4;base64".to_owned();
    assert!(warnings(&note).contains(&Warning::EmbeddedDataRemoved { header }));
    Ok(())
}

#[test]
fn how_a_list_is_marked_or_counted_is_reported() -> Result<()> {
    for (html, lost) in [
        (
            "<ol style=\"list-style-type:lower-roman;\"><li>i</li></ol>",
            "list-style-type",
        ),
        ("<ol type=\"a\"><li>i</li></ol>", "type"),
        ("<ol reversed=\"reversed\"><li>i</li></ol>", "reversed"),
        ("<ol><li value=\"7\">i</li></ol>", "value"),
        (
            "<ul style=\"list-style-type:square;\"><li>i</li></ul>",
            "list-style-type",
        ),
    ] {
        let formatting = lost.to_owned();
        assert_eq!(
            warnings(&convert(html)?),
            [Warning::FormattingLost { formatting }],
            "{html}"
        );
    }
    for usual in [
        "<ol style=\"list-style-type:decimal;\"><li>i</li></ol>",
        "<ol type=\"1\"><li>i</li></ol>",
        "<ul style=\"list-style-type:disc;\"><li>i</li></ul>",
    ] {
        blocks(usual)?;
    }
    Ok(())
}

#[test]
fn a_quotation_keeps_its_marks_and_a_preview_its_description() -> Result<()> {
    assert_eq!(blocks("<p>He said <q>come <b>in</b></q>.</p>")?.len(), 1);
    let text = convert("<p>He said <q>come in</q>.</p>")?
        .document
        .plain_text();
    assert_eq!(text, "He said \u{201C}come in\u{201D}.");
    let preview = "<section class=\"link-embed\" data-url=\"https://e.example/p\" data-title=\"The page\" \
                   data-description=\"What it is about\">&nbsp;</section>";
    let text = convert(preview)?.document.plain_text();
    assert_eq!(text, "The page What it is about");
    Ok(())
}
