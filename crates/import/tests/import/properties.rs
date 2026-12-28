//! Properties that hold for any input.

use std::collections::HashSet;
use std::io::Cursor;

use anyhow::Result;
use proptest::prelude::*;
use serde_json::{Value, json};
use zettel_import::{Archive, Export, Limits, NoteId};

use crate::support::{Reader, all, convert, meta, open_with, parse, zip};

pub(crate) fn config(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        // A failing input belongs in a test, not in a file next to the sources.
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// Pieces of markup that a random mixture of characters would hardly ever form.
fn markup() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => "[a-z]{1,8}[ \n]?",
        4 => prop::sample::select(vec![
            "<p>", "</p>", "<div class=\"trilium-tabs\">", "</div>", "<ul>", "<ol start=\"-4\">",
            "<ul class=\"todo-list\">", "<li>", "</li>", "</ul>", "</ol>", "<b>", "</b>", "<i>",
            "</i>", "<a href=\"#root/child\">", "<a href=\"x:y\">", "<a href>", "</a>", "<table>",
            "<tr>", "<td colspan=9>", "<th>", "<caption>", "</table>", "<figure>", "<figcaption>",
            "</figure>", "<pre>", "<code class=\"language-\">", "</pre>", "<h1>", "<h2>", "</h2>",
            "<details>", "<summary>", "</details>", "<aside class=\"admonition\">", "</aside>",
            "<blockquote>", "</blockquote>", "<img src=x alt=y>", "<br>", "<hr>", "<svg>",
            "<title>", "</title>", "</svg>", "<math>", "<select>", "<option>", "<template>",
            "</template>", "<textarea>", "</textarea>", "<noscript>", "</noscript>", "<head>",
            "<body>", "<frameset>", "<input type=checkbox checked>", "<form>", "<button>",
            "<span style=\"color:red;width:\">", "</span>", "<section data-url=\"\">", "<video>",
            "<!--c-->", "<![CDATA[", "]]>", "&amp;", "&nbsp;", "&#0;", "<x-y>", "</",
        ]).prop_map(str::to_owned),
    ];
    prop::collection::vec(piece, 0..60).prop_map(|pieces| pieces.concat())
}

fn json_value() -> impl Strategy<Value = Value> {
    let key = prop::sample::select(vec![
        "noteId",
        "title",
        "type",
        "children",
        "attributes",
        "attachments",
        "dataFileName",
        "dirFileName",
        "isClone",
        "noImport",
        "name",
        "value",
        "attachmentId",
        "format",
        "prefix",
    ]);
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        prop::sample::select(vec![
            "a", "b", "c", "text", "label", "../x", "x.html", "", "\0"
        ])
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(6, 80, 6, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::btree_map(key.clone().prop_map(str::to_owned), inner, 0..8)
                .prop_map(|fields| Value::Object(fields.into_iter().collect())),
        ]
    })
}

/// Opens an export made of these bytes, whatever they are, and looks at each note.
fn analyse(bytes: Vec<u8>) -> Result<Export<Reader>> {
    let limits = Limits {
        max_total_bytes: 10_000_000,
        ..Limits::default()
    };
    let mut export = open_with(bytes, &limits)?;
    all(&mut export)?;
    Ok(export)
}

/// Counts the notes in a list of entries as anybody would who knows the format, and collects what each entry says
/// without those below it.
fn count(files: &Value, entries: &mut Vec<Value>) -> usize {
    let (mut notes, mut clones, mut originals) = (0, HashSet::new(), HashSet::new());
    let mut open: Vec<&Value> = files.as_array().into_iter().flatten().collect();
    while let Some(entry) = open.pop() {
        let Some(fields) = entry.as_object() else {
            continue;
        };
        let children = &entry["children"];
        open.extend(children.as_array().into_iter().flatten());
        let has_children = !children.is_null() && *children != json!([]);
        let is_set = |name: &str| entry[name] == json!(true) || entry[name] == json!(1);
        if is_set("noImport") && entry["noteId"].is_null() && !has_children {
            continue;
        }
        let mut fields = fields.clone();
        fields.remove("children");
        entries.push(Value::Object(fields));
        let id = entry["noteId"]
            .as_str()
            .and_then(|id| NoteId::parse(id).ok());
        match id {
            Some(id) if is_set("isClone") => {
                clones.insert(id);
            }
            id => {
                notes += 1;
                originals.extend(id);
            }
        }
    }
    notes + clones.difference(&originals).count()
}

proptest! {
    #![proptest_config(config(256))]

    #[test]
    fn any_bytes_are_a_result_or_an_error(bytes in prop::collection::vec(any::<u8>(), 0..2000)) {
        let _ = Archive::open(Cursor::new(bytes.clone()), &Limits::default());
        let _ = parse(&bytes);
    }

    #[test]
    fn a_damaged_archive_never_panics(
        damage in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12),
    ) {
        let tree = json!([
            {"noteId": "a", "title": "A", "type": "text", "dataFileName": "a.html"},
            {"noteId": "b", "title": "B", "type": "code", "dataFileName": "b.txt"},
        ]);
        let mut bytes = zip(&[
            ("!!!meta.json", &meta(&tree)),
            ("a.html", b"<p>some text</p>"),
            ("b.txt", b"some code"),
        ]).unwrap();
        for (position, value) in damage {
            *position.get_mut(&mut bytes) = value;
        }
        let _ = analyse(bytes);
    }

    #[test]
    fn any_html_converts(html in prop_oneof![any::<String>(), markup()]) {
        convert(&html).unwrap();
    }

    #[test]
    fn any_html_bytes_convert(html in prop::collection::vec(any::<u8>(), 0..500)) {
        let tree = json!([{"noteId": "a", "title": "", "type": "text", "dataFileName": "a"}]);
        analyse(zip(&[("!!!meta.json", &meta(&tree)), ("a", &html)]).unwrap()).unwrap();
    }

    #[test]
    fn any_tree_accounts_for_every_note(files in prop::collection::vec(json_value(), 0..6)) {
        let files = Value::from(files);
        let bytes = zip(&[("!!!meta.json", &meta(&files)), ("x.html", b"<p>x</p>")]).unwrap();
        let mut export = analyse(bytes).unwrap();
        let mut entries = Vec::new();
        prop_assert_eq!(export.tree().note_count(), count(&files, &mut entries));
        let ids: Vec<_> = export.tree().notes().iter().map(|note| note.id.to_string()).collect();
        for (id, raw) in ids.iter().zip(export.raw_notes(0..ids.len()).unwrap()) {
            let raw: Value = serde_json::from_str(&raw).unwrap();
            prop_assert_eq!(raw["noteId"].as_str(), Some(id.as_str()));
            // `repair` changes the ones that have one.
            let is_repaired = raw.to_string().contains(char::REPLACEMENT_CHARACTER);
            prop_assert!(is_repaired || entries.contains(&raw));
        }
    }
}
