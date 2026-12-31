//! How much memory a conversion takes.

use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_import::ImportError;

use crate::support::{export, id, note, page};

/// Markup of the kinds that take the most, some hundred kilobytes each.
fn heavy() -> Vec<String> {
    let links = (0..5_000).map(|n| format!("<a href=\"https://a.example/{n}\">x</a> "));
    vec![
        "word ".repeat(100_000),
        "<p>word word</p>".repeat(20_000),
        "<p></p>".repeat(40_000),
        "<b>x</b> ".repeat(20_000),
        "<br>".repeat(60_000),
        "<br>x".repeat(60_000),
        links.collect(),
        format!(
            "<table>{}</table>",
            "<tr><td>a</td><td>b</td></tr>".repeat(10_000)
        ),
        format!("<ul>{}</ul>", "<li>a</li>".repeat(20_000)),
        "<img src=\"photo.png\">".repeat(10_000),
        format!("<b><i><u><s>{}", "<p>x".repeat(20_000)),
        "<!--c-->".repeat(20_000),
        "<span style=\"color:#123456\">x</span>".repeat(10_000),
        format!(
            "<img src=\"data:image/png;base64,{}\">",
            "abcd".repeat(100_000)
        ),
        format!("<pre><code>{}</code></pre>", "x = 1\n".repeat(60_000)),
        format!(
            "<pre>{}</pre>",
            "<a href=\"https://a.example/x\">x</a>\n".repeat(5_000)
        ),
        "<?php f($a && $b) ?>".repeat(10_000),
        "<?=?>".repeat(60_000),
        format!("<?php {}", "a&bcd".repeat(80_000)),
        "<img srcset=\"photo.png 1x, photo.png 2x\">".repeat(10_000),
        // Too much for the parser, so that only the text is kept.
        format!("{}{}", "<div>".repeat(200), "<br>x".repeat(60_000)),
    ]
}

#[test]
fn a_conversion_takes_no_more_memory_than_it_may() -> Result<()> {
    for html in heavy() {
        let start: String = html.chars().take(40).collect();
        let tree = json!([note("a", "A", "text", "text/html", "A.html")]);
        let page = page("A", &html);
        let mut export = export(&tree, &[("A.html", page.as_bytes()), ("photo.png", b"png")])?;
        let id = id("a")?;
        let mut room = 100_000;
        let taken = loop {
            let mut converted = None;
            let taken = allocation_counter::measure(|| {
                converted = Some(export.convert_within(&id, room));
            });
            let taken = usize::try_from(taken.bytes_max)?;
            assert!(taken <= room, "{start}: {taken} instead of {room}");
            match converted.context("it was not called")? {
                Ok(_converted) => break taken,
                Err(ImportError::NoRoom { needs }) if needs > room => room = needs,
                Err(error) => return Err(error.into()),
            }
        };
        // Nor is it far less: somebody else could have had it.
        assert!(taken > room / 8, "{start}: only {taken} of {room}");
    }
    Ok(())
}
