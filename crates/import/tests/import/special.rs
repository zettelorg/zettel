//! Notes that only Trilium can show: what there is to read in them comes along.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_import::{Block, ConvertedNote, LinkTarget, TextKind, UnresolvedReason, Warning};

use crate::support::{all, block, export, id, only_run, paragraph, target, warnings};

/// One note of this type with this content and these attributes, beside one text and one script.
fn special(kind: &str, content: &str, attributes: Value) -> Result<ConvertedNote> {
    let tree = json!([
        {"noteId": "odd", "title": "Odd", "type": kind, "mime": "", "dataFileName": "odd.json",
         "attributes": attributes},
        {"noteId": "text", "title": "Text", "type": "text", "dataFileName": "text.html"},
        {"noteId": "script", "title": "Script", "type": "code", "mime": "application/javascript;env=frontend",
         "dataFileName": "script.js"},
    ]);
    let files: [(&str, &[u8]); 3] = [
        ("odd.json", content.as_bytes()),
        ("text.html", b"<p>x</p>"),
        ("script.js", b"x()"),
    ];
    Ok(export(&tree, &files)?.convert(&id("odd")?)?)
}

fn code(blocks: &[Block]) -> Vec<(Option<&str>, &str)> {
    let code = blocks.iter().filter_map(|block| match block {
        Block::Code(code) => {
            let language = code.language.as_ref().map(|it| it.as_str());
            Some((language, code.text.as_str()))
        }
        Block::Text(_) | Block::Divider | Block::Table(_) | Block::Image(_) | Block::File(_) => {
            None
        }
    });
    code.collect()
}

#[test]
fn a_diagram_is_its_source() -> Result<()> {
    let source = "graph TD;\n  A-->B;\n";
    let note = special("mermaid", source, json!([]))?;
    assert_eq!(code(&note.document.blocks), [(Some("mermaid"), source)]);
    assert_eq!(warnings(&note), [Warning::DiagramAsCode]);
    let empty = special("mermaid", " \n", json!([]))?;
    assert!(empty.document.blocks.is_empty() && empty.warnings.is_empty());
    Ok(())
}

#[test]
fn a_saved_search_is_what_it_asks_for() -> Result<()> {
    let label = |query: &str| json!([{"type": "label", "name": "searchString", "value": query}]);
    let old = r##"{"searchString":"#book"}"##;
    for (content, attributes, queries) in [
        (old, json!([]), vec!["#book"]),
        ("{}", label("note.title %= 'a'"), vec!["note.title %= 'a'"]),
        ("", label("#book"), vec!["#book"]),
        (old, label("#book"), vec!["#book"]),
        (old, label("#film"), vec!["#film", "#book"]),
        // Nothing that is not understood is left out.
        (r#"{"a":1}"#, json!([]), vec![r#"{"a":1}"#]),
        ("{}", json!([]), vec![]),
    ] {
        let note = special("search", content, attributes)?;
        let found = code(&note.document.blocks);
        assert_eq!(
            found,
            queries.iter().map(|it| (None, *it)).collect::<Vec<_>>()
        );
        let expected = queries.first().map(|_| Warning::SearchAsText);
        assert_eq!(warnings(&note), expected.into_iter().collect::<Vec<_>>());
    }
    Ok(())
}

#[test]
fn a_web_view_is_a_link_to_its_page() -> Result<()> {
    let of = |address: &str| {
        let label = json!([{"type": "label", "name": "webViewSrc", "value": address}]);
        special("webView", "", label)
    };
    let note = of("https://a.example/x")?;
    let run = only_run(&note.document.blocks)?;
    assert_eq!(run.text, "https://a.example/x");
    assert!(matches!(target(run), Some(LinkTarget::External(_))));
    assert_eq!(warnings(&note), [Warning::WebViewAsLink]);
    let note = of("javascript:x()")?;
    assert_eq!(note.document.blocks, [paragraph("javascript:x()")]);
    Ok(())
}

#[test]
fn what_another_note_renders_is_a_link_to_that() -> Result<()> {
    let of = |note: &str| {
        let relation = json!([{"type": "relation", "name": "renderNote", "value": note}]);
        special("render", "", relation)
    };
    let note = of("text")?;
    let run = only_run(&note.document.blocks)?;
    assert_eq!(run.text, "Text");
    assert!(matches!(target(run), Some(LinkTarget::Note { note, .. }) if note.as_str() == "text"));
    assert_eq!(warnings(&note), [Warning::RenderedNoteAsLink]);
    for (other, words, reason) in [
        ("script", "Script", UnresolvedReason::TargetSkipped),
        ("nobody", "nobody", UnresolvedReason::NotInExport),
    ] {
        let note = of(other)?;
        assert_eq!(note.document.blocks, [paragraph(words)]);
        let reasons = note.unresolved_links.items.iter().map(|link| link.reason);
        assert_eq!(reasons.collect::<Vec<_>>(), [reason]);
    }
    Ok(())
}

/// The original is on the page as well, so nothing of it is lost.
#[test]
fn drawings_have_their_words_and_the_original() -> Result<()> {
    let map = r#"{"nodeData": {"id": "root", "topic": "Garden", "expanded": true, "children": [
        {"id": "a", "topic": "Beds", "children": [{"topic": "North"}]}, {"topic": "Shed", "style": {"x": 1}}]},
        "arrows": []}"#;
    let item = |text: &str, children| block(TextKind::Bulleted, text, children);
    let beds = item("Beds", vec![item("North", vec![])]);
    let garden = item("Garden", vec![beds, item("Shed", vec![])]);
    let canvas = r#"{"type": "excalidraw", "elements": [
        {"type": "rectangle", "x": 1}, {"type": "text", "text": "two\nlines", "originalText": "two lines"},
        {"type": "text", "text": "gone", "isDeleted": true}, {"type": "text", "text": "last"}], "files": {}}"#;
    let texts = vec![paragraph("two lines"), paragraph("last")];
    for (kind, content, words) in [
        ("mindMap", map, vec![garden]),
        ("canvas", canvas, texts),
        ("canvas", "{}", vec![]),
        ("mindMap", "no JSON", vec![]),
        ("spreadsheet", "{\"sheets\": {}}", vec![]),
    ] {
        let note = special(kind, content, json!([]))?;
        let Some((Block::File(original), before)) = note.document.blocks.split_last() else {
            anyhow::bail!("{kind}: {:?}", note.document);
        };
        assert_eq!(original.entry.as_str(), "odd.json");
        assert_eq!(original.name, "Odd.json");
        assert_eq!(before, words, "{kind} {content}");
        assert_eq!(warnings(&note), [Warning::DrawingAsText]);
    }
    Ok(())
}

#[test]
fn what_has_nothing_to_read_is_still_skipped() -> Result<()> {
    for kind in [
        "relationMap",
        "noteMap",
        "launcher",
        "doc",
        "contentWidget",
        "hologram",
    ] {
        let tree = json!([{"noteId": "a", "title": "A", "type": kind, "dataFileName": "a.json"}]);
        let outcomes = all(&mut export(&tree, &[("a.json", b"{}")])?)?;
        assert!(outcomes[0].1.is_err(), "{kind}");
    }
    Ok(())
}
