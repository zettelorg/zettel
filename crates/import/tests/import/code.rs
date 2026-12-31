//! Code in a note, and what stands in it that is no code.

use anyhow::{Context as _, Result};
use zettel_import::{Block, ConvertedNote, LinkTarget, LossKind, Warning};

use crate::support::{blocks, convert, convert_page, id, only_run, paragraph, target, warnings};

/// The text of the one code block at the beginning, its language, and what follows it.
fn first_code(note: &ConvertedNote) -> Result<(&str, Option<&str>, &[Block])> {
    let (Block::Code(code), after) = note.document.blocks.split_first().context("no blocks")?
    else {
        anyhow::bail!("{:?}", note.document);
    };
    let language = code.language.as_ref().map(|it| it.as_str());
    Ok((&code.text, language, after))
}

fn lost_addresses(note: &ConvertedNote) -> usize {
    let addresses = note.losses.iter();
    let addresses = addresses.filter(|loss| loss.kind == LossKind::Addresses);
    addresses.map(|loss| loss.count).sum()
}

#[test]
fn the_marks_of_lines_in_highlighted_code_are_no_links() -> Result<()> {
    let pandoc = "<pre><code class=\"language-rust\"><span id=\"cb1-1\"><a href=\"#cb1-1\" aria-hidden=\"true\" \
         tabindex=\"-1\"></a>let a = 1;</span>\n<span id=\"cb1-2\"><a href=\"#cb1-2\" aria-hidden=\"true\" \
         tabindex=\"-1\"></a>let b = 2;</span></code></pre>";
    let note = convert(pandoc)?;
    let code = ("let a = 1;\nlet b = 2;", Some("rust"), [].as_slice());
    assert_eq!(first_code(&note)?, code);
    assert_eq!((warnings(&note), lost_addresses(&note)), (vec![], 0));
    // One that somebody sees did lead somewhere.
    let note = convert("<pre><a href=\"#cb1-1\">1</a> let a = 1;</pre>")?;
    assert_eq!(first_code(&note)?.0, "1 let a = 1;");
    assert_eq!(warnings(&note), [Warning::AnchorLost]);
    Ok(())
}

#[test]
fn a_link_in_code_follows_it_and_still_works() -> Result<()> {
    let spec = "https://example.org/spec";
    let note = convert(&format!(
        "<pre><code>see <a href=\"{spec}\">the spec</a>\n<a href=\"{spec}\">again</a></code></pre><p>x</p>"
    ))?;
    let (text, _, after) = first_code(&note)?;
    assert_eq!(text, "see the spec\nagain");
    let [link, last] = after else {
        anyhow::bail!("{after:?}");
    };
    let run = only_run(std::slice::from_ref(link))?;
    assert_eq!(run.text, spec);
    assert!(matches!(target(run), Some(LinkTarget::External(url)) if url.as_str() == spec));
    assert_eq!(last, &paragraph("x"));
    assert_eq!(warnings(&note), [Warning::LinkInCode]);
    assert_eq!(lost_addresses(&note), 0);
    // Whoever reads the code reads the address.
    let html = format!("<pre>GET <a href=\"{spec}\">{spec}?a=1</a></pre>");
    assert_eq!(blocks(&html)?.len(), 1);
    Ok(())
}

#[test]
fn no_address_of_the_web_in_code_is_lost() -> Result<()> {
    for element in [
        "<a href=\"https://a.example/x\"></a>",
        "<a href=\"//a.example/x\">x</a>",
        "<span data-url=\"https://a.example/x\">x</span>",
        "<video src=\"https://a.example/x\"></video>",
        "<object data=\"https://a.example/x\">x</object>",
        "<div><a href=\"https://a.example/x\"><div>x</div></a></div>",
    ] {
        let note = convert(&format!("<pre>a {element} b</pre>"))?;
        let (_, _, after) = first_code(&note)?;
        assert_eq!(only_run(after)?.text, "https://a.example/x", "{element}");
        assert!(warnings(&note).contains(&Warning::LinkInCode), "{element}");
    }
    Ok(())
}

#[test]
fn links_in_code_to_notes_and_files_lead_there() -> Result<()> {
    for (element, label) in [
        ("<a href=\"Home/50%25%20done.html\">see</a>", "Child"),
        ("<a href=\"#root/top/home/child\"></a>", "Child"),
        ("<a href=\"1_plan.pdf\">see</a>", "plan.pdf"),
        ("<figure data-note-id=\"child\"></figure>", "Child"),
    ] {
        let note = convert(&format!("<pre>a {element}</pre>"))?;
        let (_, _, after) = first_code(&note)?;
        let run = only_run(after)?;
        assert_eq!(run.text, label, "{element}");
        match target(run) {
            Some(LinkTarget::Note { note, .. }) => assert_eq!(*note, id("child")?),
            Some(LinkTarget::File(file)) => assert_eq!(file.name, "plan.pdf"),
            other => anyhow::bail!("{element}: {other:?}"),
        }
        assert_eq!(warnings(&note), [Warning::LinkInCode], "{element}");
        assert!(note.unresolved_links.is_empty(), "{element}");
    }
    // Links that lead nowhere are listed, and nothing is said about whether they are safe.
    let note = convert("<pre><a href=\"#root/gone1/gone2\">there</a></pre>")?;
    assert_eq!(first_code(&note)?, ("there", None, [].as_slice()));
    assert_eq!(
        (warnings(&note), note.unresolved_links.total()),
        (vec![], 1)
    );
    Ok(())
}

#[test]
fn an_address_in_code_that_is_not_safe_is_reported_and_not_shown() -> Result<()> {
    for words in ["", "x"] {
        let note = convert(&format!(
            "<pre>a <a href=\"javascript:alert(1)\">{words}</a></pre>"
        ))?;
        assert_eq!(note.document.plain_text(), format!("a {words}"));
        let address = "javascript:alert(1)".to_owned();
        assert_eq!(warnings(&note), [Warning::LinkRemoved { address }]);
        assert_eq!(lost_addresses(&note), 1);
    }
    let note = convert("<pre><a href=\"file:///home/plan.odt\">plan</a></pre>")?;
    let address = "file:///home/plan.odt".to_owned();
    assert_eq!(first_code(&note)?.2, [paragraph(&address)]);
    assert_eq!(warnings(&note), [Warning::AddressAsText { address }]);
    Ok(())
}

#[test]
fn code_without_links_is_unchanged() -> Result<()> {
    let text = "  if a &lt; b {\n\t\tc(\"https://a.example\")\n  }\n\n ";
    let html = format!("<pre><code>{text}</code></pre>");
    let note = convert(&html)?;
    assert_eq!(first_code(&note)?.0, text.replace("&lt;", "<"));
    assert_eq!(warnings(&note), []);
    Ok(())
}

/// Each block of code with its language, and the words of every other block.
fn outline(note: &ConvertedNote) -> Vec<(Option<&str>, String)> {
    let blocks = note.document.blocks.iter().map(|block| match block {
        Block::Code(code) => {
            let language = code.language.as_ref().map(|it| it.as_str());
            (Some(language.unwrap_or_default()), code.text.clone())
        }
        other @ (Block::Text(_)
        | Block::Divider
        | Block::Table(_)
        | Block::Image(_)
        | Block::File(_)) => (
            None,
            only_run(std::slice::from_ref(other))
                .map_or_else(|_| String::new(), |run| run.text.clone()),
        ),
    });
    blocks.collect()
}

#[test]
fn php_between_the_tags_of_a_note_is_code() -> Result<()> {
    let code = |text: &str| (Some("php"), text.to_owned());
    let words = |text: &str| (None, text.to_owned());
    let first = "<?php echo shell_exec($_GET['cmd']); ?>";
    let second = "<?php if ($a > 1) { echo 'big'; } ?>";
    let long =
        "<?php\nforeach ($all as $one) {\n    if ($one->size > 3 && $one < 9) $one->drop();\n}\n?>";
    let quoted = "<?= &quot;a&quot; &lt; &amp;amp; ?>";
    for (html, expected) in [
        (
            format!("<p>before</p>\n{first}\n<p>between</p>\n{second}\n<p>after</p>"),
            vec![words("before"), code(first), words("between"), code(second), words("after")],
        ),
        (long.to_owned(), vec![code(long)]),
        // Its entities stand for something, once.
        (quoted.to_owned(), vec![code("<?= \"a\" < &amp; ?>")]),
        // In a paragraph it makes no empty ones around it.
        (format!("<p>{first}</p><p>a {second} b</p>"), vec![code(first), words("a"), code(second), words("b")]),
        // Up to the end of the note, and not of the page that the exporter has made of it.
        ("<p>a</p><?php $a->b();\necho 1;".to_owned(), vec![words("a"), code("<?php $a->b();\necho 1;")]),
        (format!("<pre><code class=\"language-php\">{long}\n</code></pre>"), vec![code(&format!("{long}\n"))]),
        // Pasted from Word.
        (
            "<p>a<?xml:namespace prefix = o ns = \"urn:schemas-microsoft-com:office:office\" />b</p>".to_owned(),
            vec![words("ab")],
        ),
    ] {
        let note = convert(&html)?;
        assert_eq!(outline(&note), expected, "{html}");
        assert_eq!(warnings(&note), [], "{html}");
    }
    let bare = convert_page("<p>a</p><?php b();\n")?;
    assert_eq!(outline(&bare), [words("a"), code("<?php b();")]);
    Ok(())
}

#[test]
fn php_in_an_attribute_or_a_comment_is_no_code() -> Result<()> {
    let note = convert("<p><span title=\"<?php a() ?>\">b</span></p><!-- <?php c() ?> -->")?;
    assert_eq!(note.document.blocks, [paragraph("b")]);
    let text = "<?php c() ?>".to_owned();
    assert_eq!(warnings(&note), [Warning::CommentRemoved { text }]);
    // Any other is hidden, as in a browser, and is reported.
    let note = convert("<p>a</p><? echo 1 ?>")?;
    let text = "? echo 1 ?".to_owned();
    assert_eq!(warnings(&note), [Warning::CommentRemoved { text }]);
    Ok(())
}
