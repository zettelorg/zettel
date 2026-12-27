//! Reading the metadata.

use anyhow::Result;
use serde_json::json;
use zettel_import::{BodyFormat, Limits, MetaError, NoteTree, NoteType, RejectedProblem, Warning};

use crate::support::{id, meta, parse as read};

#[test]
fn a_note_is_read_with_all_its_parts() -> Result<()> {
    let tree = read(&meta(&json!([{
        "isClone": false, "noteId": "a1", "notePath": ["a1"], "title": "A", "prefix": "P",
        "notePosition": 10, "isExpanded": true, "type": "code", "mime": "text/x-python",
        "dataFileName": "A.py", "futureField": {"deep": [1]},
        "attributes": [
            {"type": "label", "name": "idea", "value": "", "isInheritable": false, "position": 10},
            {"type": "label", "name": "readOnly", "value": ""},
            {"type": "label", "name": "area", "value": "Rome", "isInheritable": true},
            {"type": "label", "name": "label:area", "value": "promoted,single,text"},
            {"type": "relation", "name": "template", "value": "b2", "isInheritable": false},
            {"type": "future", "name": "x", "value": "y"}
        ],
        "attachments": [{"attachmentId": "att1", "title": "f.bin", "role": "file",
                         "mime": "application/octet-stream", "dataFileName": "A_f.bin"}]
    }])))?;
    let [note] = tree.notes() else {
        anyhow::bail!("{:?}", tree.notes());
    };
    assert_eq!(tree.app_version(), Some("0.0.0-test"));
    assert_eq!((&*note.title, &*note.mime), ("A", "text/x-python"));
    assert_eq!(note.prefix.as_deref(), Some("P"));
    assert_eq!(note.note_type, NoteType::Code);
    assert_eq!(note.format, BodyFormat::Html);
    assert_eq!(note.data_file.as_ref().map(|p| p.as_str()), Some("A.py"));
    assert_eq!(
        note.labels.iter().map(|it| &**it).collect::<Vec<_>>(),
        ["idea"]
    );
    assert_eq!(note.other_attributes, 5);
    let attachment = &note.attachments[0];
    assert_eq!(attachment.id.as_str(), "att1");
    assert_eq!(
        attachment.data_file.as_ref().map(|p| p.as_str()),
        Some("A_f.bin")
    );
    Ok(())
}

#[test]
fn order_comes_from_the_lists_and_paths_from_the_folders() -> Result<()> {
    let tree = read(&meta(&json!([
        {"noteId": "a", "title": "A", "type": "text", "dirFileName": "A", "dataFileName": "A.html",
         "children": [
            {"noteId": "c", "title": "C", "type": "text", "notePosition": 20,
             "dirFileName": "C", "children": [
                {"noteId": "d", "title": "D", "type": "text", "dataFileName": "D.html"}
             ]},
            {"noteId": "b", "title": "B", "type": "text", "notePosition": 10}
         ]},
        {"noteId": "e", "title": "E", "type": "text"},
        {"noImport": true, "dataFileName": "index.html"}
    ])))?;
    let notes: Vec<_> = tree
        .notes()
        .iter()
        .map(|note| (note.id.as_str(), note.parent.as_ref().map(|p| p.as_str())))
        .collect();
    assert_eq!(
        notes,
        [
            ("a", None),
            ("c", Some("a")),
            ("d", Some("c")),
            ("b", Some("a")),
            ("e", None)
        ]
    );
    let deepest = tree.note(&id("d")?).and_then(|note| note.data_file.clone());
    assert_eq!(deepest.as_ref().map(|p| p.as_str()), Some("A/C/D.html"));
    assert_eq!(tree.note_count(), 5, "the navigation page is not a note");
    Ok(())
}

#[test]
fn malformed_parts_are_reported_and_the_rest_is_kept() -> Result<()> {
    let tree = read(&meta(&json!([
        42,
        {"title": "No id", "type": "text", "children": [
            {"noteId": "kid", "title": 7, "type": null, "prefix": [], "attributes": "none"}
        ]},
        {"noteId": "../x", "title": "Bad id", "type": "code"},
        {"noteId": "a", "title": "A", "type": "text", "dataFileName": "../A.html",
         "attributes": [{"name": "x"}, null, {"type": "label", "name": "ok"}],
         "attachments": [{"title": "no id"}, 1]},
        {"noteId": "a", "title": "A again", "type": "text"},
        {"noteId": "gone", "isClone": true, "title": "Orphan", "type": "text"},
        {"noteId": "gone", "isClone": true, "title": "Orphan", "type": "text"}
    ])))?;
    let kid = tree.note(&id("kid")?);
    assert!(kid.is_some_and(|kid| kid.title.is_empty() && kid.parent.is_none()));
    assert_eq!(kid.map(|kid| kid.note_type.as_str()), Some(""));
    let problems: Vec<_> = tree
        .rejected()
        .iter()
        .map(|note| (&*note.title, note.problem))
        .collect();
    assert_eq!(
        problems,
        [
            ("No id", RejectedProblem::InvalidId),
            ("Bad id", RejectedProblem::InvalidId),
            ("A again", RejectedProblem::DuplicateId),
            ("Orphan", RejectedProblem::CloneWithoutOriginal),
        ]
    );
    let note = tree.note(&id("a")?);
    assert_eq!(note.map(|note| note.labels.len()), Some(1));
    assert_eq!(note.and_then(|note| note.data_file.as_ref()), None);
    let count = |wanted: &dyn Fn(&Warning) -> bool| {
        let all = tree.warnings().items.iter();
        all.filter(|found| wanted(&found.warning)).count()
    };
    assert_eq!(count(&|w| *w == Warning::MalformedEntry), 1);
    // One of them stands for the attributes of the first child, which are not a list at all.
    assert_eq!(
        count(&|w| *w == Warning::MalformedAttributes { count: 1 }),
        1
    );
    assert_eq!(
        count(&|w| *w == Warning::MalformedAttributes { count: 2 }),
        1
    );
    assert_eq!(
        count(&|w| *w == Warning::MalformedAttachments { count: 2 }),
        1
    );
    let title = "No id".to_owned();
    assert_eq!(
        count(&|w| *w
            == Warning::ParentUnusable {
                title: title.clone()
            }),
        1
    );
    assert_eq!(count(&|w| matches!(w, Warning::InvalidFileName { .. })), 1);
    Ok(())
}

#[test]
fn clones_cannot_make_the_tree_cyclic() -> Result<()> {
    let clone_of = |note: &str, inner: serde_json::Value| json!({"noteId": note, "isClone": true, "title": "", "type": "text", "children": [inner]});
    let tree = read(&meta(&json!([
        clone_of("a", json!({"noteId": "b", "title": "B", "type": "text"})),
        clone_of("b", json!({"noteId": "a", "title": "A", "type": "text"})),
    ])))?;
    assert_eq!(tree.clones().len(), 2);
    assert!(tree.notes().iter().all(|note| note.parent.is_none()));
    Ok(())
}

#[test]
fn files_that_are_not_an_export() {
    let parse = |json: &str| read(json.as_bytes()).map(|_| ());
    assert!(matches!(parse("{"), Err(MetaError::InvalidJson { .. })));
    assert!(matches!(parse(""), Err(MetaError::InvalidJson { .. })));
    assert!(matches!(parse("[]"), Err(MetaError::NotAnExport)));
    assert!(matches!(
        parse(r#"{"formatVersion":2}"#),
        Err(MetaError::NotAnExport)
    ));
    assert!(matches!(
        parse(r#"{"files":[]}"#),
        Err(MetaError::UnsupportedVersion { found }) if found == "none"
    ));
    assert!(matches!(
        parse(r#"{"formatVersion":1,"files":[]}"#),
        Err(MetaError::UnsupportedVersion { found }) if found == "1"
    ));
    assert!(matches!(
        read(b"{\"formatVersion\":2,\"files\":[],\"x\":\"\xFF\"}"),
        Err(MetaError::InvalidJson { .. })
    ));
    assert!(parse("\u{FEFF}{\"formatVersion\":2,\"files\":[]}").is_ok());
}

/// A hundred thousand levels would be as many calls if anything here called itself.
#[test]
fn notes_that_are_too_deep_move_up_to_the_deepest_level() -> Result<()> {
    let nested = |levels: usize| {
        let mut json = r#"{"formatVersion":2,"files":["#.to_owned();
        for level in 1..=levels {
            json += &format!(r#"{{"noteId":"n{level}","type":"text","children":["#);
        }
        json += &"]}".repeat(levels);
        json += "]}";
        read(json.as_bytes())
    };
    let tree = nested(62)?;
    assert!(tree.warnings().is_empty());
    let parent = |tree: &NoteTree, level: usize| {
        let note = tree.notes().get(level - 1);
        let parent = note.and_then(|note| note.parent.as_ref());
        parent.map(ToString::to_string)
    };
    assert_eq!(parent(&tree, 62).as_deref(), Some("n61"));
    let tree = nested(100_000)?;
    assert_eq!((tree.notes().len(), tree.note_count()), (100_000, 100_000));
    for level in [62, 63, 64, 100_000] {
        assert_eq!(parent(&tree, level).as_deref(), Some("n61"), "{level}");
    }
    assert_eq!(tree.warnings().total(), 100_000 - 62);
    let first = tree.warnings().items.first();
    let first = first.map(|found| (found.note.as_ref().map(|it| it.as_str()), &found.warning));
    assert_eq!(first, Some((Some("n63"), &Warning::NestedTooDeep)));
    Ok(())
}

/// Every export has three entries more than notes: what the exporter adds for a browser.
#[test]
fn a_hundred_thousand_notes_are_not_too_many() -> Result<()> {
    let notes = (0..100_000).map(|number| json!({"noteId": number.to_string()}));
    let own = ["navigation.html", "index.html", "style.css"];
    let own = own.map(|name| json!({"noImport": true, "dataFileName": name}));
    let entries: Vec<_> = notes.chain(own).collect();
    assert_eq!(read(&meta(&json!(entries)))?.notes().len(), 100_000);
    Ok(())
}

/// Postgres keeps the metadata of each note, and refuses a number with that many digits.
#[test]
fn a_number_that_is_too_large_does_not_stop_the_import() -> Result<()> {
    let tree = read(br#"{"formatVersion":2,"files":[{"noteId":"a","x":1e400000}]}"#)?;
    assert_eq!(tree.notes().len(), 1);
    Ok(())
}

#[test]
fn a_flag_does_not_make_notes_disappear() -> Result<()> {
    let tree = read(&meta(&json!([
        {"noImport": true, "title": "Has an id", "noteId": "a", "type": "text"},
        {"noImport": true, "title": "Has children", "children": [
            {"noteId": "b", "title": "B", "type": "text"}
        ]},
        {"noImport": true, "dataFileName": "style.css", "children": []},
    ])))?;
    let notes: Vec<_> = tree.notes().iter().map(|note| note.id.as_str()).collect();
    assert_eq!(notes, ["a", "b"]);
    assert_eq!(tree.rejected().len(), 1);
    assert_eq!(tree.note_count(), 3);
    Ok(())
}

#[test]
fn children_that_are_not_a_list_are_reported() -> Result<()> {
    let tree = read(&meta(&json!([
        {"noteId": "a", "title": "A", "type": "text", "children": {"noteId": "b"}},
        {"noteId": "c", "title": "C", "type": "text", "children": null},
    ])))?;
    let warnings: Vec<_> = tree
        .warnings()
        .items
        .iter()
        .map(|found| (found.note.as_ref().map(|n| n.as_str()), &found.warning))
        .collect();
    assert_eq!(warnings, [(Some("a"), &Warning::MalformedChildren)]);
    Ok(())
}

#[test]
fn notes_below_an_unusable_entry_say_that_they_moved() -> Result<()> {
    let tree = read(&meta(&json!([
        {"noteId": "a", "title": "A", "type": "text"},
        {"noteId": "a", "title": "Double", "type": "text", "children": [
            {"noteId": "b", "title": "B", "type": "text"}
        ]},
        {"noteId": "a", "isClone": true, "title": "Clone", "type": "text", "children": [
            {"noteId": "c", "title": "C", "type": "text"}
        ]},
    ])))?;
    let moved: Vec<_> = tree
        .warnings()
        .items
        .iter()
        .map(|found| found.warning.to_string())
        .collect();
    assert_eq!(
        moved,
        [
            "its parent `Double` cannot be imported, so it moves up",
            "its parent `Clone` cannot be imported, so it moves up"
        ]
    );
    Ok(())
}

#[test]
fn half_an_emoji_does_not_stop_the_import() -> Result<()> {
    let tree = read(
        br#"{"formatVersion":2,"files":[{"noteId":"a","title":"cut \ud83d","type":"text"}]}"#,
    )?;
    let note = tree.note(&id("a")?).map(|note| &*note.title);
    assert_eq!(note, Some("cut \u{FFFD}"));
    Ok(())
}

#[test]
fn long_texts_are_cut_and_shared_files_are_refused() -> Result<()> {
    let tree = read(&meta(&json!([
        {"noteId": "a", "title": "é".repeat(2000), "mime": "m".repeat(300), "type": "file",
         "dataFileName": "a.bin", "attachments": [
            {"attachmentId": "x", "dataFileName": "a.bin"},
            {"attachmentId": "y", "dataFileName": "y.bin"}
         ]},
        {"noteId": "b", "title": "B", "type": "text", "dataFileName": "a.bin"},
    ])))?;
    let [note] = tree.notes() else {
        anyhow::bail!("{:?}", tree.notes());
    };
    assert_eq!(note.title.chars().count(), 500);
    assert_eq!(&*note.mime, "");
    let files: Vec<_> = note
        .attachments
        .iter()
        .map(|attachment| attachment.data_file.is_some())
        .collect();
    assert_eq!(files, [false, true]);
    let found: Vec<_> = tree.warnings().items.iter().map(|w| &w.warning).collect();
    let name = "a.bin".to_owned();
    assert_eq!(
        found,
        [
            &Warning::TitleShortened,
            &Warning::InvalidMimeType,
            &Warning::SharedFile { name },
        ]
    );
    let problems: Vec<_> = tree.rejected().iter().map(|note| note.problem).collect();
    assert_eq!(problems, [RejectedProblem::SharedFile]);
    Ok(())
}

#[test]
fn the_caller_sets_the_length_of_titles() -> Result<()> {
    let json = meta(&json!([
        {"noteId": "a", "title": "ééééé", "type": "text"},
        {"noteId": "b", "title": "éééé éé", "prefix": "123456", "type": "text"},
    ]));
    let limits = Limits {
        max_title_chars: 5,
        ..Limits::default()
    };
    let tree = NoteTree::parse(&json, &limits)?;
    let titles: Vec<_> = tree
        .notes()
        .iter()
        .map(|note| (&*note.title, note.prefix.as_deref()))
        .collect();
    // A space at the cut goes too.
    assert_eq!(titles, [("ééééé", None), ("éééé", Some("12345"))]);
    let warnings: Vec<_> = tree
        .warnings()
        .items
        .iter()
        .map(|found| (found.note.as_ref().map(|n| n.as_str()), &found.warning))
        .collect();
    let shortened = (Some("b"), &Warning::TitleShortened);
    assert_eq!(warnings, [shortened, shortened]);
    Ok(())
}

#[test]
fn titles_have_no_control_characters() -> Result<()> {
    let tree = read(&meta(&json!([
        {"noteId": "a", "title": "\u{1b}one\ntwo\u{85}\t", "type": "text",
         "attachments": [{"attachmentId": "x", "title": "a\r\nb.pdf"}]},
        {"noteId": "b", "title": "clean", "type": "text"},
    ])))?;
    let [first, _] = tree.notes() else {
        anyhow::bail!("{:?}", tree.notes());
    };
    assert_eq!(&*first.title, "one two");
    assert_eq!(&*first.attachments[0].title, "a  b.pdf");
    let warnings: Vec<_> = tree.warnings().items.iter().map(|w| &w.warning).collect();
    assert_eq!(warnings, [&Warning::TitleCleaned, &Warning::TitleCleaned]);
    Ok(())
}
