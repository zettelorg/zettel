//! Markup built to exhaust the stack, memory or time.

use anyhow::Result;
use zettel_import::{Block, ConvertedNote, ImageSource, Warning};

use crate::support::{convert, counted, warnings};

/// How many bytes of memory may be asked for in all for each byte of markup, freed or not. It stands for the time: that
/// depends on the machine and on what else runs there.
const MOST_WORK: u64 = 400;

/// Converts on a small stack, so that recursion too deep for a server thread shows up here.
fn convert_quickly(html: String) -> Result<ConvertedNote> {
    let bytes = u64::try_from(html.len())? + 10_000;
    let converting = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || counted(|| convert(&html)))?;
    let (converted, asked_for) = converting
        .join()
        .map_err(|_panic| anyhow::anyhow!("the conversion panicked"))??;
    anyhow::ensure!(
        asked_for < MOST_WORK * bytes,
        "asked for {} times as much memory in all",
        asked_for / bytes
    );
    converted
}

#[test]
fn deep_nesting_falls_back_to_text() -> Result<()> {
    for tag in [
        "div",
        "span",
        "b",
        "blockquote",
        "table><tr><td",
        "ul><li",
        "details",
    ] {
        let html = format!("{}<p>the text</p>", format!("<{tag}>").repeat(100_000));
        let note = convert_quickly(html)?;
        assert_eq!(warnings(&note), [Warning::MarkupTooComplex], "{tag}");
        assert!(note.document.plain_text().contains("the text"), "{tag}");
    }
    Ok(())
}

#[test]
fn the_deepest_accepted_nesting_fits_the_stack() -> Result<()> {
    for (tag, levels) in [
        ("div", 140),
        ("blockquote", 140),
        ("ul><li", 70),
        ("details", 140),
        ("figure", 140),
        ("table><tr><td", 35),
    ] {
        let html = format!("{}<p>the text</p>", format!("<{tag}>").repeat(levels));
        let note = convert_quickly(html)?;
        let expected = match tag {
            "div" | "figure" => vec![],
            _ => vec![Warning::NestingFlattened],
        };
        assert_eq!(warnings(&note), expected, "{tag}");
        assert_eq!(note.document.plain_text().trim(), "the text", "{tag}");
    }
    Ok(())
}

#[test]
fn unclosed_formatting_does_not_multiply() -> Result<()> {
    let open: String = (0..20_000).map(|n| format!("<font size={n}>")).collect();
    let note = convert_quickly(format!("{open}{}", "<p>x".repeat(200_000)))?;
    assert_eq!(warnings(&note), [Warning::MarkupTooComplex]);
    Ok(())
}

#[test]
fn endless_attributes_are_cut_short() -> Result<()> {
    let spaced: String = (0..400_000).map(|n| format!(" a{n}")).collect();
    let slashed: String = (0..400_000).map(|n| format!("/a{n}")).collect();
    for attributes in [spaced, slashed] {
        let note = convert_quickly(format!("<p{attributes}>the text</p>"))?;
        assert_eq!(warnings(&note), [Warning::MarkupTooComplex]);
        assert_eq!(note.document.plain_text(), "the text");
    }
    Ok(())
}

#[test]
fn unfinished_tags_do_not_make_the_fallback_slow() -> Result<()> {
    let deep = "<div>".repeat(1000);
    for piece in ["<a", "<!--", "<script>", "<", "</"] {
        let note = convert_quickly(format!("{deep}{}", piece.repeat(500_000)))?;
        assert_eq!(warnings(&note), [Warning::MarkupTooComplex], "{piece}");
    }
    Ok(())
}

#[test]
fn a_large_embedded_image_is_not_mistaken_for_an_attack() -> Result<()> {
    let data = "abcdefgh/+ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ijklmnopqrstuvwxyz".repeat(40_000);
    let note = convert_quickly(format!("<img src=\"data:image/png;base64,{data}\">"))?;
    assert_eq!(warnings(&note), []);
    Ok(())
}

#[test]
fn warnings_are_bounded() -> Result<()> {
    let html: String = (0..5000).map(|n| format!("<x-{n}>t</x-{n}>")).collect();
    let note = convert_quickly(html)?;
    assert!(note.warnings.len() <= 201);
    Ok(())
}

/// How often there is a warning of the kind that `is_it` knows.
fn count(note: &ConvertedNote, is_it: fn(&Warning) -> bool) -> usize {
    let warnings = note.warnings.iter().filter(|it| is_it(&it.warning));
    warnings.map(|it| it.count).sum()
}

#[test]
fn every_warning_beyond_the_most_that_are_kept_is_counted() -> Result<()> {
    // Of each kind more than are kept, and by turns.
    let html: String = (0..250)
        .map(|n| {
            format!(
                "<pre><a href=\"javascript:{n}\">x</a></pre><img src=\"no{n}.png\"><!--{n}--><x-{n}></x-{n}>\
                 <p style=\"text-align:{n}\">a<a href=\"#here\">b</a></p>"
            )
        })
        .collect();
    let note = convert_quickly(html)?;
    assert!(note.warnings.len() <= 210, "{}", note.warnings.len());
    let kinds: [fn(&Warning) -> bool; 5] = [
        |it| matches!(it, Warning::LinkRemoved { .. }),
        |it| matches!(it, Warning::MissingImage { .. }),
        |it| matches!(it, Warning::CommentRemoved { .. }),
        |it| matches!(it, Warning::UnsupportedElement { .. }),
        |it| *it == Warning::AnchorLost,
    ];
    for (nth, kind) in kinds.into_iter().enumerate() {
        assert_eq!(count(&note, kind), 250, "{nth}");
    }
    assert!(!warnings(&note).contains(&Warning::Truncated));
    Ok(())
}

#[test]
fn php_without_an_end_is_one_piece() -> Result<()> {
    for piece in [
        "<?php ",
        "<?php",
        "<?=",
        "<?",
        "<?xml ",
        "<pre><?php ",
        "<pre><?php x</pre>",
        "<?php &",
        "<title><?php ",
        "<a b=\"<?php ",
        "</<?php ",
    ] {
        convert_quickly(piece.repeat(200_000))?;
    }
    let note = convert_quickly("<?php ".repeat(200_000))?;
    assert_eq!(warnings(&note), []);
    assert_eq!(note.document.blocks.len(), 1);
    Ok(())
}

#[test]
fn much_php_stays_within_the_budget() -> Result<()> {
    for piece in [
        "<?=?>",
        "<?php a() ?><p>x</p>",
        "<pre><?=?>",
        "<p><b><?=?>",
        "<?xml ?>",
    ] {
        convert_quickly(piece.repeat(100_000))?;
    }
    Ok(())
}

#[test]
fn a_very_long_srcset_is_read_once() -> Result<()> {
    let long = (0..5_000).map(|n| format!("https://a.example/{n}.png {n}w,"));
    let note = convert_quickly(format!("<img srcset='{}'>", long.collect::<String>()))?;
    let last = "https://a.example/4999.png";
    assert!(note.document.blocks.iter().any(|block| matches!(block,
        Block::Image(image) if matches!(&image.source, ImageSource::Remote(url) if url.as_str() == last))));
    for (piece, times) in [
        (",", 1_000_000),
        ("a.png (", 200_000),
        ("a, ", 300_000),
        ("1w ", 300_000),
    ] {
        convert_quickly(format!("<img srcset='{}'>", piece.repeat(times)))?;
    }
    // Every image of a picture looks for the first source that says something.
    let (sources, images) = ("<source>".repeat(20_000), "<img>".repeat(20_000));
    convert_quickly(format!("<picture>{sources}{images}</picture>"))?;
    Ok(())
}

#[test]
fn links_in_code_do_not_multiply() -> Result<()> {
    let address = format!("https://a.example/{}", "x".repeat(7000));
    let html = format!("<pre><a href='{address}'>x{}", "<pre>y".repeat(100_000));
    convert_quickly(html)?;
    let nested = "<span data-url=x>".repeat(140);
    convert_quickly(format!("<pre>{nested}{}", "<i> </i>".repeat(40_000)))?;
    let many = (0..50_000).map(|n| format!("<a href='https://a.example/{n}'>x</a>"));
    convert_quickly(format!("<pre>{}</pre>", many.collect::<String>()))?;
    Ok(())
}

/// The budgets must leave room for notes that are long, but written by a person.
#[test]
fn long_ordinary_notes_stay_within_the_budget() -> Result<()> {
    let item = "<li>a<ul><li>b<ul class=\"todo-list\"><li><label class=\"todo-list__label\"><input \
                type=\"checkbox\"><span class=\"todo-list__label__description\">c</span></label>\
                </li></ul></li></ul></li>";
    let marks = "<p>some <b>bo<i>ld</i></b> <u>x</u> <a class=\"reference-link\" \
                 href=\"#root/top/home/child\">t</a> <span style=\"color:hsl(0, 75%, 60%);\">c\
                 </span></p>";
    let quotes = format!(
        "{}x{}",
        "<blockquote><p>q</p>".repeat(12),
        "</blockquote>".repeat(12)
    );
    for (html, times) in [
        (marks, 20_000),
        (
            "<strong><em><u><s><code>x</code></s></u></em></strong> ",
            30_000,
        ),
        ("<b>x</b> ", 100_000),
        ("<table><tr><td>a</td><td>b</td></tr></table>", 20_000),
        (item, 10_000),
        ("<ul><li>a</li></ul>", 60_000),
        (&quotes, 4000),
    ] {
        let note = convert_quickly(html.repeat(times))?;
        assert_eq!(warnings(&note), [], "{html}");
    }
    Ok(())
}
