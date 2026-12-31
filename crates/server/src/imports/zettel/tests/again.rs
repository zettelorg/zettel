//! Exported, imported and exported again: whatever is on the pages, the second export says the same as the first.

use std::collections::BTreeMap;

use proptest::prelude::*;
use zettel_api::{PageId, Timestamp, UserId};
use zettel_doc::blocks::{read as read_blocks, seed_again};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use zettel_doc::schema::engine_config;
use zettel_import::EntryPath;

use super::super::super::blocks::FileContent;
use super::*;

/// Whoever has written every comment, and imports them.
const ANA: u32 = 80;

/// A page as an export has it.
#[derive(Debug, Clone)]
struct Page {
    id: String,
    above: Option<String>,
    title: String,
    names: Vec<String>,
    /// Each with its id and its name.
    files: Vec<(String, String)>,
    blocks: Value,
    threads: Value,
}

/// The archive that an export of these pages is.
fn archive(pages: &[Page]) -> Result<Vec<u8>> {
    let mut entries = Vec::new();
    for (at, page) in pages.iter().enumerate() {
        let files = page.files.iter().map(|(id, name)| {
            json!({ "id": id, "name": name, "kind": "document", "size_bytes": 3, "path": format!("{}/{name}", page.title) })
        });
        let record = json!({
            "id": page.id, "path": format!("{}.md", page.title), "space_id": null, "parent_id": page.above, "placement": { "at": "root" },
            "position": format!("a{at:03}"), "title": page.title, "other_names": page.names, "icon": null,
            "created_at": "2026-12-27T10:00:00Z", "updated_at": "2026-12-27T10:00:00Z", "tags": [], "files": files.collect::<Vec<_>>(),
            "content": { "state": "whole", "blocks": page.blocks }, "threads": page.threads,
        });
        entries.push((format!("zettel/pages/{}.json", page.id), record.to_string()));
        let files = page.files.iter();
        entries.extend(files.map(|(_, name)| (format!("{}/{name}", page.title), name.clone())));
    }
    let manifest = json!({
        "format": "zettel-export", "version": 1, "doc_schema_version": 5, "app_version": "0.0.0",
        "exported_at": "2026-12-27T10:00:00Z", "content": "markdown", "exported": { "what": "workspace" },
        "workspace": { "id": uuid(90), "name": "Family" }, "spaces": [], "tags": [], "people": [],
        "counts": { "pages": 0, "files": 0, "file_bytes": 0 }, "left_out": [],
    });
    entries.push(("zettel/export.json".to_owned(), manifest.to_string()));
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in entries {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Imports an archive, and says of each page what another export of it says.
fn imported(zip: Vec<u8>) -> Result<Vec<Page>> {
    let mut session = session(zip)?;
    session.importer = Some(UserId(uuid(ANA).parse()?));
    let root = PageId::generate();
    let mut pages = Vec::new();
    for number in 0..session.export.count() {
        let ordinal = ItemOrdinal(u32::try_from(number)?);
        let bounds = Bounds {
            room: PLENTY,
            is_over: &|| false,
        };
        let whole = whole(&mut session, ordinal, &[], bounds)?;
        let mut told = counts(&whole);
        told.retain(|(warning, _)| *warning != W::CommentAsOwn);
        assert_eq!(told, [], "something is lost");
        let [part] = <[_; 1]>::try_from(whole.parts).ok().context("one page")?;
        let above = session.places.above(ordinal, root).first().copied();
        let name = |content: &FileContent| match content {
            FileContent::Entry(entry) => EntryPath::file_name(entry).to_owned(),
            FileContent::Embedded(_) => String::new(),
        };
        let threads = part.extras.threads.iter().map(|thread| {
            let said = thread.comments.iter().map(|said| {
                let by = json!({ "kind": "person", "person": { "user_id": uuid(ANA), "display_name": "Ana" }, "through": null });
                json!({ "id": uuid(70), "by": by, "said": { "kind": "text", "text": said.body },
                        "created_at": Timestamp::from(said.created_at), "edited_at": said.edited_at.map(Timestamp::from) })
            });
            json!({ "id": thread.id, "anchor": thread.anchor, "status": { "state": "open" }, "comments": said.collect::<Vec<_>>() })
        });
        pages.push(Page {
            id: session
                .places
                .page(ordinal)
                .context("no page")?
                .0
                .to_string(),
            above: above
                .filter(|above| *above != root)
                .map(|above| above.0.to_string()),
            title: part.title.as_str().to_owned(),
            names: part
                .extras
                .other_names
                .iter()
                .map(|name| name.as_str().to_owned())
                .collect(),
            files: part
                .files
                .iter()
                .map(|file| (file.id.0.to_string(), name(&file.content)))
                .collect(),
            threads: threads.collect::<Vec<_>>().into(),
            blocks: serde_json::to_value(&part.blocks)?,
        });
    }
    Ok(pages)
}

/// The blocks in their one form.
fn canonical(blocks: &Value) -> Result<Value> {
    let blocks: Vec<Block> = serde_json::from_value(blocks.clone())?;
    let snapshot = seed_again(&blocks)?;
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let page = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
    Ok(serde_json::to_value(read_blocks(&page.tree()?))?)
}

/// What the pages say, with the names of things in the place of their ids. The files are those that a page shows.
fn said(pages: &[Page]) -> Result<Vec<Value>> {
    let mut called = BTreeMap::new();
    for page in pages {
        called.insert(page.id.clone(), format!("page {}", page.title));
        for (id, name) in &page.files {
            called.insert(id.clone(), format!("file {name}"));
        }
        for (nth, thread) in page.threads.as_array().into_iter().flatten().enumerate() {
            let id = thread["id"].as_str().context("no id")?;
            called.insert(id.to_owned(), format!("thread {nth}"));
        }
    }
    let pages = pages.iter().map(|page| {
        let page = json!([
            page.title,
            page.above,
            page.names,
            canonical(&page.blocks)?,
            page.threads
        ]);
        let text = called.iter();
        let text = text.fold(page.to_string(), |text, (id, name)| text.replace(id, name));
        anyhow::Ok(serde_json::from_str(&text)?)
    });
    pages.collect()
}

/// Some text of a page, which can name any of so many pages, and the file and the threads of its own.
fn line(page: u32, pages: u32) -> impl Strategy<Value = Value> {
    let mark = prop_oneof![
        Just(json!({ "type": "bold" })),
        Just(json!({ "type": "code" })),
        Just(json!({ "type": "color", "text": "rose", "background": null })),
        Just(json!({ "type": "link", "href": "https://example.org/a?b=c#d" })),
        Just(json!({ "type": "link", "href": format!("zettel:file/{}", uuid(200 + page)) })),
        (1..=pages)
            .prop_map(|to| json!({ "type": "link", "href": format!("zettel:page/{}", uuid(to)) })),
        (0..2_u32).prop_map(
            move |nth| json!({ "type": "comment", "thread_id": uuid(300 + page * 2 + nth) })
        ),
    ];
    let piece = prop_oneof![
        4 => ("[a-zé🍲 *<&]{1,8}", prop::option::of(mark)).prop_map(|(words, mark)| {
            text(&words, mark.into_iter().collect::<Vec<_>>().into())
        }),
        1 => Just(json!({ "type": "line_break" })),
        1 => (1..=pages).prop_map(|to| json!({ "type": "page_link", "page_id": uuid(to) })),
    ];
    prop::collection::vec(piece, 0..5).prop_map(Value::from)
}

fn block(page: u32, pages: u32) -> impl Strategy<Value = Value> {
    let line = || line(page, pages);
    let own = uuid(200 + page);
    let content = prop_oneof![
        line().prop_map(|text| json!({ "type": "paragraph", "text": text })),
        line().prop_map(|text| json!({ "type": "heading", "level": "two", "text": text })),
        line().prop_map(|text| json!({ "type": "bulleted", "text": text })),
        (line(), prop::option::of(1..9_u32)).prop_map(|(text, start)| json!({ "type": "numbered", "start": start, "text": text })),
        line().prop_map(|text| json!({ "type": "todo", "state": "done", "text": text })),
        line().prop_map(|text| json!({ "type": "toggle", "text": text })),
        line().prop_map(|text| json!({ "type": "callout", "icon": "💡", "color": "green", "text": text })),
        "[a-z\n{};]{0,20}".prop_map(|text| json!({ "type": "code", "language": "rust", "long_lines": "wrap", "text": text })),
        "[a-z<>/]{0,20}".prop_map(|text| json!({ "type": "html", "height": 90, "text": text })),
        Just(json!({ "type": "divider" })),
        (10..=100_u32).prop_map(move |width| json!({ "type": "image", "file_id": own, "alt": "A", "width": width, "align": "end" })),
        (1..=pages).prop_map(|to| json!({ "type": "page_link", "page_id": uuid(to) })),
        (line(), line()).prop_map(|(one, two)| json!({ "type": "table", "rows": [{ "cells": [
            { "kind": "header", "columns": 1, "rows": 1, "text": one },
            { "kind": "data", "columns": 2, "rows": 1, "text": two },
        ] }] })),
    ];
    (content, 0..4_u32)
        .prop_map(|(content, indent)| json!({ "id": null, "indent": indent, "content": content }))
}

/// Where a server says that a thread is: on the words with its mark, or on none any more.
fn anchor(blocks: &Value, thread: &str) -> Value {
    let blocks: Vec<Block> = serde_json::from_value(blocks.clone()).unwrap();
    let marked = zettel_doc::blocks::marked(&blocks).into_iter();
    let mut marked = marked.filter(|words| words.thread.0.to_string() == thread);
    match marked.next() {
        Some(words) => json!({ "kind": "text", "quote": words.quote }),
        None => json!({ "kind": "detached", "quote": "words" }),
    }
}

/// A few pages in a tree. Each is after the one that it is below, and the order of the list is that among siblings.
fn pages() -> impl Strategy<Value = Vec<Page>> {
    (1..6_u32).prop_flat_map(|count| {
        let one = move |number: u32| {
            let blocks = prop::collection::vec(block(number, count), 0..6);
            (blocks, prop::option::of(1..=count)).prop_map(move |(mut blocks, above)| {
                for (at, block) in blocks.iter_mut().enumerate() {
                    block["id"] = format!("b{at}").into();
                }
                let person = json!({ "kind": "person", "person": { "user_id": uuid(ANA), "display_name": "Ana" }, "through": null });
                // An export has them in that form.
                let blocks = canonical(&blocks.into()).unwrap();
                let threads = (0..2).map(|nth| json!({
                    "id": uuid(300 + number * 2 + nth), "anchor": anchor(&blocks, &uuid(300 + number * 2 + nth)),
                    "status": { "state": "open" }, "comments": [comment(person.clone(), json!([text("Why?", json!([]))]))],
                }));
                Page {
                    id: uuid(number),
                    above: above.filter(|above| *above < number).map(uuid),
                    title: format!("Page {number}"),
                    names: vec![format!("Also {number}")],
                    files: vec![(uuid(200 + number), format!("file{number}.bin"))],
                    threads: threads.collect::<Vec<_>>().into(),
                    blocks,
                }
            })
        };
        (1..=count).map(one).collect::<Vec<_>>()
    })
}

/// Sorted by their titles: a page comes before those below it in one order, and by its number in the other.
fn by_title(mut pages: Vec<Page>) -> Vec<Page> {
    pages.sort_by(|one, other| one.title.cmp(&other.title));
    // A file that no page shows does not come, and the comments have an id of the test.
    for page in &mut pages {
        let shown = page.blocks.to_string();
        page.files.retain(|(id, _)| shown.contains(id.as_str()));
    }
    pages
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn an_export_that_was_imported_says_the_same_again(pages in pages()) {
        let first = said(&by_title(pages.clone())).unwrap();
        let here = imported(archive(&pages).unwrap()).unwrap();
        // No id of the file is one here.
        let ours = format!("{here:?}");
        for old in pages.iter().flat_map(|page| {
            let files = page.files.iter().map(|(id, _)| id);
            files.chain([&page.id])
        }) {
            prop_assert!(!ours.contains(old.as_str()), "{old} is left");
        }
        prop_assert_eq!(&said(&by_title(here.clone())).unwrap(), &first);
        let there = imported(archive(&here).unwrap()).unwrap();
        prop_assert_eq!(&said(&by_title(there)).unwrap(), &first);
        // And siblings are in the order that they were in.
        let order = |pages: &[Page]| -> Vec<(Option<String>, String)> {
            let title = |id: &String| pages.iter().find(|page| page.id == *id).map(|page| page.title.clone());
            let of = pages.iter().map(|page| (page.above.as_ref().and_then(title), page.title.clone()));
            let mut of: Vec<_> = of.collect();
            of.sort_by_key(|(above, _)| above.clone());
            of
        };
        prop_assert_eq!(order(&here), order(&pages));
    }
}
