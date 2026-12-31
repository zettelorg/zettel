//! What becomes of a page of another workspace, whatever its file says.

use std::io::{Cursor, Write as _};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{Block, ImportWarning as W, ItemOrdinal, StartImport, ThreadAnchor, WarningCount};
use zettel_db::imports::{NewItemState, ResolvedBy};

use super::super::labels::{Labelled, Labels};
use super::super::testing::{read, session};
use super::super::whole::{Bounds, Whole, whole};

const PLENTY: usize = 4 << 30;

fn uuid(number: u32) -> String {
    format!("00000000-0000-7000-8000-{number:012}")
}

fn text(text: &str, marks: Value) -> Value {
    json!({ "type": "text", "text": text, "marks": marks })
}

fn paragraph(text: Value) -> Value {
    json!({ "id": null, "indent": 0, "content": { "type": "paragraph", "text": text } })
}

fn file(number: u32, name: &str) -> Value {
    json!({ "id": uuid(number), "name": name, "kind": "image", "size_bytes": 3, "path": format!("_files/{name}") })
}

fn comment(by: Value, text: Value) -> Value {
    json!({ "id": uuid(70), "by": by, "said": { "kind": "text", "text": text },
            "created_at": "2026-12-27T10:00:00.000000Z", "edited_at": null })
}

/// The pages 1, 2 and so on of one space, each with these files, blocks and threads.
fn export(pages: &[(Value, Value, Value)], files: &[&str]) -> Result<Vec<u8>> {
    zipped(entries(pages, files))
}

fn entries(pages: &[(Value, Value, Value)], files: &[&str]) -> Vec<(String, Vec<u8>)> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for (number, (files, blocks, threads)) in (1..).zip(pages) {
        let page = json!({
            "id": uuid(number), "path": format!("{number}.md"), "space_id": null, "parent_id": null,
            "placement": { "at": "root" }, "position": format!("a{number}"), "title": format!("Page {number}"),
            "other_names": ["Another"], "created_at": "2026-12-27T10:00:00Z", "updated_at": "2026-12-28T10:00:00Z", "icon": "🍲", "tags": [], "files": files,
            "content": { "state": "whole", "blocks": blocks }, "threads": threads,
        });
        entries.push((format!("{number}.md"), b"# A page".to_vec()));
        entries.push((
            format!("zettel/pages/{}.json", uuid(number)),
            page.to_string().into_bytes(),
        ));
    }
    let files = files.iter();
    entries.extend(files.map(|name| (format!("_files/{name}"), b"png".to_vec())));
    let manifest = json!({
        "format": "zettel-export", "version": 1, "doc_schema_version": 5, "app_version": "0.0.0",
        "exported_at": "2026-12-27T10:00:00Z", "content": "markdown", "exported": { "what": "workspace" },
        "workspace": { "id": uuid(90), "name": "Family" }, "spaces": [], "tags": [],
        "people": [{ "user_id": uuid(80), "display_name": "Ana" }],
        "counts": { "pages": 0, "files": 0, "file_bytes": 0 }, "left_out": [],
    });
    entries.push((
        "zettel/export.json".to_owned(),
        manifest.to_string().into_bytes(),
    ));
    entries
}

fn zipped(entries: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// The first page, and the ids that the pages have now.
fn first(zip: Vec<u8>) -> Result<(Whole, Vec<String>)> {
    let mut session = session(zip)?;
    let pages = (0..2).filter_map(|number| session.places.page(ItemOrdinal(number)));
    let pages = pages.map(|page| page.0.to_string()).collect();
    let bounds = Bounds {
        room: PLENTY,
        is_over: &|| false,
    };
    Ok((whole(&mut session, ItemOrdinal(0), &[], bounds)?, pages))
}

fn counts(whole: &Whole) -> Vec<(W, u32)> {
    let counts = whole.tally.counts().into_iter();
    counts
        .map(|WarningCount { warning, count }| (warning, count))
        .collect()
}

/// An id in the file only says which page, file or thread of the file is meant.
#[test]
fn what_a_page_names_is_what_is_new_here() -> Result<()> {
    let link = |to: String| json!([{ "type": "link", "href": to }]);
    let to_page = |number| link(format!("zettel:page/{}", uuid(number)));
    let to_file = |number| link(format!("zettel:file/{}", uuid(number)));
    let image = |number| json!({ "id": null, "indent": 0, "content": { "type": "image", "file_id": uuid(number), "alt": "A", "width": 40 } });
    let blocks = json!([
        paragraph(json!([
            text("next", to_page(2)),
            text("gone", to_page(9)),
            text("web", link("https://example.org".to_owned())),
            { "type": "page_link", "page_id": uuid(2) },
            { "type": "page_link", "page_id": uuid(9) },
            { "type": "mention", "id": "m", "user_id": uuid(80) },
            { "type": "mention", "id": "n", "user_id": uuid(81) },
        ])),
        image(30),
        image(30),
        // It is on another page, is not in the archive, or is nowhere.
        image(31),
        image(32),
        image(39),
        paragraph(json!([text("map", to_file(30)), text("lost", to_file(39))])),
        { "id": null, "indent": 0, "content": { "type": "page_link", "page_id": uuid(9) } },
        { "id": null, "indent": 0, "content": { "type": "unsupported", "name": "whiteboard", "text": "a\nb" } },
    ]);
    let files = json!([
        file(30, "map.png"),
        file(32, "lost.png"),
        file(33, "beside.png")
    ]);
    let zip = export(
        &[
            (files, blocks, json!([])),
            (json!([file(31, "other.png")]), json!([]), json!([])),
        ],
        &["map.png", "beside.png", "other.png"],
    )?;
    let (whole, pages) = first(zip.clone())?;
    let [part] = &whole.parts[..] else {
        anyhow::bail!("{:?}", whole.parts);
    };
    assert_eq!(
        part.extras.icon.as_ref().map(|icon| icon.as_str()),
        Some("🍲")
    );
    assert_eq!(part.extras.other_names.len(), 1);
    let names: Vec<_> = part.files.iter().map(|file| &*file.name).collect();
    assert_eq!(names, ["map.png", "other.png"]);
    let [map, other] = [0, 1].map(|at: usize| part.files[at].id.0.to_string());
    let mut json = serde_json::to_string(&part.blocks)?;
    for (id, name) in [(&pages[1], "PAGE"), (&map, "MAP"), (&other, "OTHER")] {
        json = json.replace(id, name);
    }
    assert!(!json.contains("00000000-0000"), "an old id is left: {json}");
    let line: Value = serde_json::from_str(&json)?;
    assert_eq!(
        line[0]["content"]["text"],
        json!([
            text("next", link("zettel:page/PAGE".to_owned())),
            text("gone", json!([])),
            text("web", link("https://example.org".to_owned())),
            { "type": "page_link", "page_id": "PAGE" },
            text("(a page that was not imported)", json!([])),
            text("@Ana", json!([])),
            text("@Someone", json!([])),
        ])
    );
    let shown: Vec<_> = (1..6).map(|at| &line[at]["content"]["file_id"]).collect();
    assert_eq!(
        shown,
        [
            &json!("MAP"),
            &json!("MAP"),
            &json!("OTHER"),
            &Value::Null,
            &Value::Null
        ]
    );
    assert_eq!(
        line[6]["content"]["text"],
        json!([
            text("map", link("zettel:file/MAP".to_owned())),
            text("lost", json!([]))
        ])
    );
    assert_eq!(line[7]["content"]["type"], "paragraph");
    assert_eq!(
        line[8]["content"]["text"],
        json!([text("a", json!([])), { "type": "line_break" }, text("b", json!([]))])
    );
    assert_eq!(
        counts(&whole),
        [
            (W::UnsupportedElement, 1),
            (W::MissingImage, 2),
            (W::MissingAttachment, 1),
            (W::LinkUnresolved, 3),
            (W::MentionAsText, 2),
        ]
    );

    // The analysis has said the same, and which files no page shows.
    let found = read(zip)?;
    let item = &found.items[0];
    let of = found.read(item).context("it was not read")?;
    let own = |number| uuid(number);
    assert_eq!(of.shows, [own(30), own(31)]);
    let NewItemState::Pending { attachments, .. } = &item.state else {
        anyhow::bail!("{item:?}");
    };
    assert_eq!(attachments, &[(own(30), 3), (own(33), 3)]);
    Ok(())
}

/// Threads come in the name of whoever imports them, each word that somebody else wrote with their name.
#[test]
fn what_was_said_about_a_page_comes_along() -> Result<()> {
    let person = |number, name| json!({ "kind": "person", "person": { "user_id": uuid(number), "display_name": name }, "through": null });
    let thread = |number: u32, anchor: Value, status: Value, comments: Value| json!({ "id": uuid(number), "anchor": anchor, "status": status, "comments": comments });
    let mark = |number| json!([{ "type": "comment", "thread_id": uuid(number) }]);
    let open = json!({ "state": "open" });
    let at = "2026-12-27T11:00:00Z";
    let threads = json!([
        thread(
            60,
            json!({ "kind": "text", "quote": "Soup" }),
            json!({ "state": "resolved", "by": { "user_id": uuid(80), "display_name": "Ana" }, "at": at }),
            json!([
                comment(
                    person(80, "Ana"),
                    json!([text("Salt?", json!([])), { "type": "page_link", "page_id": uuid(9) }])
                ),
                comment(
                    json!({ "kind": "gone" }),
                    json!([{ "type": "mention", "id": null, "user_id": uuid(80) }])
                ),
            ])
        ),
        thread(
            61,
            json!({ "kind": "page" }),
            open.clone(),
            json!([
                { "id": uuid(71), "by": { "kind": "gone" }, "said": { "kind": "unreadable" }, "created_at": at, "edited_at": null },
            ])
        ),
        // The same one again.
        thread(
            60,
            json!({ "kind": "page" }),
            open,
            json!([comment(person(80, "Ana"), json!([text("x", json!([]))]))])
        ),
    ]);
    let blocks = json!([paragraph(json!([
        text("Soup", mark(60)),
        text(" and ", mark(61)),
        text("bread", mark(69))
    ])),]);
    let (whole, _) = first(export(&[(json!([]), blocks, threads)], &[])?)?;
    let part = whole.parts.first().context("no page")?;
    let [thread] = &part.extras.threads[..] else {
        anyhow::bail!("{:?}", part.extras.threads);
    };
    assert_ne!(thread.id.0.to_string(), uuid(60));
    assert!(matches!(
        thread.anchor,
        ThreadAnchor::Text { quote: Some(_) }
    ));
    assert!(matches!(thread.resolved, Some((ResolvedBy::Another, _))));
    let said = thread.comments.iter().map(|comment| &comment.body);
    let bold = json!([{ "type": "bold" }]);
    assert_eq!(
        serde_json::to_value(said.collect::<Vec<_>>())?,
        json!([
            [
                text("Ana:", bold.clone()),
                text(" Salt?(a page that was not imported)", json!([]))
            ],
            [text("Someone:", bold), text(" @Ana", json!([]))],
        ])
    );
    // Only the thread that is there has its mark.
    let first: &Block = part.blocks.first().context("no block")?;
    let line = serde_json::to_value(first)?;
    let marks: Vec<_> = (0..3)
        .map(|at| &line["content"]["text"][at]["marks"])
        .collect();
    let own = json!([{ "type": "comment", "thread_id": thread.id }]);
    assert_eq!(marks, [&own, &json!([]), &json!([])]);
    assert_eq!(
        counts(&whole),
        [
            (W::LinkUnresolved, 1),
            (W::MentionAsText, 1),
            (W::CommentByAnother, 2),
            (W::CommentsLeftOut, 2),
        ]
    );
    Ok(())
}

/// Nobody can choose a file that is not there, so it is said before.
#[test]
fn a_file_that_the_archive_does_not_have_is_counted() -> Result<()> {
    let mut outside = file(31, "map.png");
    outside["path"] = json!("../map.png");
    let files = json!([file(30, "lost.png"), outside, file(32, "there.png")]);
    let found = read(export(&[(files, json!([]), json!([]))], &["there.png"])?)?;
    let told = found.warnings(&found.items[0]).into_iter();
    let told: Vec<_> = told.map(|it| (it.warning, it.count)).collect();
    assert_eq!(told, [(W::AttachmentWithoutContent, 2)]);
    Ok(())
}

/// Nothing of it is lost: the page has the file that could not be read, and what people have read of it.
#[test]
fn a_page_that_cannot_be_read_has_its_original() -> Result<()> {
    let zip = export(&[(json!([]), json!([{ "id": 1 }]), json!([]))], &[])?;
    let (whole, _) = first(zip.clone())?;
    assert!(whole.is_lost);
    assert_eq!(counts(&whole), [(W::DamagedContent, 1)]);
    let files = whole.parts.iter().flat_map(|part| &part.files);
    let files: Vec<_> = files.map(|file| file.name.clone()).collect();
    assert_eq!(files, [format!("{}.json", uuid(1)), "1.md".to_owned()]);
    let found = read(zip)?;
    assert!(found.is_hopeless(&found.items[0]));
    Ok(())
}

/// It is said that a file stays out, and which one: nobody else would know.
#[test]
fn an_original_that_is_too_large_is_counted_and_named() -> Result<()> {
    let zip = export(&[(json!([]), json!([{ "id": 1 }]), json!([]))], &[])?;
    let bounds = Bounds {
        room: PLENTY,
        is_over: &|| false,
    };
    // More than the text that people read, and less than the file for Zettel.
    let mut session = session(zip)?;
    session.max_file_bytes = 50;
    let whole = whole(&mut session, ItemOrdinal(0), &[], bounds)?;
    assert_eq!(
        counts(&whole),
        [(W::DamagedContent, 1), (W::FilesLeftOut, 1)]
    );
    let part = &whole.parts[0];
    let names: Vec<_> = part.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["1.md"]);
    let blocks = serde_json::to_string(&part.blocks)?;
    assert!(blocks.contains(&format!("{}.json", uuid(1))), "{blocks}");
    Ok(())
}

/// A page that is too long for this server goes on below its own, and each thread is where its words are.
#[test]
fn a_thread_goes_with_its_words() -> Result<()> {
    let mark = |number| json!([{ "type": "comment", "thread_id": uuid(number) }]);
    let mut blocks = vec![paragraph(json!([text("word", json!([]))])); 30_000];
    blocks[5] = paragraph(json!([text("both", mark(60))]));
    blocks[25_000] = paragraph(json!([text("both", mark(60)), text("late", mark(61))]));
    let thread = |number: u32, anchor: Value| {
        json!({ "id": uuid(number), "anchor": anchor, "status": { "state": "open" },
                "comments": [comment(json!({ "kind": "gone" }), json!([text("x", json!([]))]))] })
    };
    let words = json!({ "kind": "text", "quote": null });
    let threads = json!([
        thread(60, words.clone()),
        thread(61, words),
        thread(62, json!({ "kind": "page" })),
    ]);
    let (whole, _) = first(export(&[(json!([]), blocks.into(), threads)], &[])?)?;
    let [one, two] = &whole.parts[..] else {
        anyhow::bail!("{} pages", whole.parts.len());
    };
    assert_eq!((one.extras.threads.len(), two.extras.threads.len()), (2, 1));
    let marked = |part: &super::super::parts::Part| -> Vec<_> {
        let marked = zettel_doc::blocks::marked(&part.blocks);
        marked.into_iter().map(|it| it.thread).collect()
    };
    assert_eq!(marked(one), [one.extras.threads[0].id]);
    assert_eq!(marked(two), [two.extras.threads[0].id]);
    Ok(())
}

/// Whatever a file names is a [`Foreign`](zettel_import::Foreign) to everybody but these three, which put ids of this server
/// in its place. Whoever adds a line here decides that one more place may read an id of a file as it is.
#[test]
fn only_the_translation_reads_the_ids_of_a_file() -> Result<()> {
    let mut found = Vec::new();
    let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut open = vec![sources.clone()];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            let name = path.strip_prefix(&sources)?.display().to_string();
            if path.is_dir() {
                open.push(path);
            } else if name.ends_with(".rs")
                && !name.contains("test")
                && std::fs::read_to_string(&path)?.contains(".to_translate(")
            {
                found.push(name);
            }
        }
    }
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "imports/zettel/properties.rs",
            "imports/zettel/rewrite.rs",
            "imports/zettel/threads.rs"
        ]
    );
    Ok(())
}

/// Whatever was one page of Zettel is one again, however many cells or blocks it has.
#[test]
fn the_largest_page_stays_one() -> Result<()> {
    let cell = json!({ "kind": "data", "columns": 1, "rows": 1, "text": [] });
    let row = json!({ "cells": vec![cell; 60] });
    let table = json!({ "id": null, "indent": 0, "content": { "type": "table", "rows": vec![row; 1_000] } });
    for blocks in [json!([table]), vec![paragraph(json!([])); 20_000].into()] {
        let count = blocks.as_array().map(Vec::len);
        let (whole, _) = first(export(&[(json!([]), blocks, json!([]))], &[])?)?;
        assert_eq!(whole.parts.len(), 1);
        assert_eq!(Some(whole.parts[0].blocks.len()), count);
        assert_eq!(counts(&whole), []);
    }
    Ok(())
}

/// A workspace can have 5,000 tags, and all of them can come along.
#[test]
fn every_tag_is_offered() {
    let mut labels = Labels::default();
    for number in 0..5_000 {
        let mut labelled = Labelled::default();
        labelled.add(format!("tag {number}").try_into().unwrap(), None);
        labels.add(&labelled);
    }
    let (tags, left_out) = labels.most_used(StartImport::MAX_TAGS);
    assert_eq!((tags.len(), left_out), (5_000, 0));
}

mod again;
mod of_properties;
mod said;

/// What an import asks for is what it takes: nobody else would know of the rest.
#[test]
fn a_page_takes_no_more_memory_than_it_may() -> Result<()> {
    let block = |content: Value| json!({ "id": null, "indent": 0, "content": content });
    let short = paragraph(
        json!([text("word", json!([])), { "type": "line_break" }, text("b", json!([{ "type": "bold" }]))]),
    );
    let cell = json!({ "kind": "data", "columns": 1, "rows": 1, "text": [text("a", json!([]))] });
    let thread = |number: u32| {
        let said = comment(
            json!({ "kind": "gone" }),
            json!([text("Is the cabin booked?", json!([]))]),
        );
        json!({ "id": uuid(number), "anchor": { "kind": "page" }, "status": { "state": "open" }, "comments": vec![said; 20] })
    };
    // As many properties as there is place for, each with its options, beside a short text.
    let options: Vec<_> = (0..40).map(|nth| json!({ "id": uuid(1_000 + nth), "name": format!("Option {nth}"), "color": "blue" })).collect();
    let select = |number: u32| {
        json!({ "id": uuid(number), "name": format!("Select {number}"), "kind": "select", "home": "workspace",
        "options": options, "value": { "kind": "select", "option": options[0] } })
    };
    let selects: Vec<Value> = (100..600).map(select).collect();
    for (blocks, threads) in [
        (vec![short; 6_000], json!([])),
        (
            vec![block(
                json!({ "type": "table", "rows": vec![json!({ "cells": vec![cell; 10] }); 600] }),
            )],
            json!([]),
        ),
        (
            vec![block(
                json!({ "type": "code", "language": null, "long_lines": "wrap", "text": "x = [1, 2]\n".repeat(60_000) }),
            )],
            json!([]),
        ),
        (
            Vec::new(),
            (100..400).map(thread).collect::<Vec<_>>().into(),
        ),
        (Vec::new(), json!("properties")),
    ] {
        let start: String = json!(blocks.first()).to_string().chars().take(80).collect();
        let has_properties = threads == "properties";
        let threads = if has_properties { json!([]) } else { threads };
        let mut entries = entries(&[(json!([]), blocks.into(), threads)], &[]);
        for (name, json) in &mut entries {
            if has_properties && name.starts_with("zettel/pages/") {
                let mut page: Value = serde_json::from_slice(json)?;
                page["properties"] = json!(selects);
                *json = page.to_string().into_bytes();
            }
        }
        let mut session = session(zipped(entries)?)?;
        let mut room = 1 << 20;
        let taken = loop {
            let bounds = Bounds {
                room,
                is_over: &|| false,
            };
            (session.room, session.is_all) = (room, false);
            let mut made = None;
            let taken = allocation_counter::measure(|| {
                made = Some(whole(&mut session, ItemOrdinal(0), &[], bounds));
            });
            let taken = usize::try_from(taken.bytes_max)?;
            assert!(taken <= room, "{start}: {taken} of {room}");
            match made.context("it was not called")? {
                Ok(_made) => break taken,
                Err(super::super::whole::NoPages::NoRoom) => room *= 2,
                Err(error) => return Err(error.into()),
            }
        };
        assert!(taken > room / 64, "{start}: only {taken} of {room}");
    }
    Ok(())
}
