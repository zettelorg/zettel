//! The file of a page, read piece by piece from an archive that anybody can have written.

use std::io::{self, Read};

use serde_json::{Value, json};
use zettel_api::{Block, ExportFormat, PropertyHome};
use zettel_export::{
    DatabasePieces, DatabaseRecord, Manifest, Metered, PageContent, PageHead, PageNotRead,
    PagePieces, PageRecord, PageRoom, PropertyHead,
};

use crate::databases::{database, uuid, values};
use crate::support::{Setting, Sheet, file_id, page_id, thread, unpacked, written};

const GOLDEN: &str = include_str!("../../../api/src/blocks_golden.json");
const PLENTY: PageRoom = within(512 << 20);

const fn within(room: usize) -> PageRoom {
    PageRoom::of(room)
}

fn head(mut json: &[u8]) -> Result<PageHead, PageNotRead> {
    PageRecord::read_head(Metered::new(&mut json, PLENTY))
}

fn pieces(mut json: impl Read, room: PageRoom) -> Result<PagePieces, PageNotRead> {
    PageRecord::read_pieces(Metered::new(&mut json, room))
}

fn record(sheet: Sheet) -> Vec<u8> {
    let name = format!("zettel/pages/{}.json", sheet.id.0);
    let mut archive = unpacked(&written(&Setting::new(ExportFormat::Markdown), &[sheet]));
    let at = archive.iter().position(|(entry, _)| *entry == name);
    archive.swap_remove(at.unwrap()).1
}

fn trip() -> Sheet {
    let blocks: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    let mut trip = Sheet::new(1, None, "Trip", blocks);
    trip.other_names = vec!["Journey".to_owned()];
    trip.files = vec![(file_id(3), "map.png".to_owned(), b"png".to_vec())];
    trip.threads = vec![thread(1, "Lanterns"), thread(2, "Whistles")];
    trip.properties = values();
    trip.database = Some(database());
    trip
}

/// What is read in pieces is what is read at once, by the types that wrote it.
#[test]
fn a_page_is_the_same_in_pieces() {
    let json = record(trip());
    // A field that is new in an export does not compile here before somebody has said what becomes of it.
    let PageRecord {
        id,
        path,
        space_id,
        parent_id,
        placement,
        position,
        title,
        other_names,
        icon,
        tags,
        created_at,
        // Nobody is made to have written something by a file.
        created_by: _,
        updated_at,
        edited_by: _,
        files,
        properties,
        database,
        content,
        threads,
    } = serde_json::from_slice(&json).unwrap();
    let expected = PageHead {
        id,
        path,
        space_id,
        parent_id,
        placement,
        position,
        title,
        other_names,
        icon,
        tags,
        created_at,
        updated_at,
        files,
        // Those that it has a value of.
        properties: values()
            .iter()
            .filter(|it| it.value.is_some())
            .map(|it| PropertyHead {
                id: it.id,
                name: it.name.as_str().to_owned(),
                home: Some(it.home),
            })
            .collect(),
        database: Some(vec![PropertyHead {
            id: serde_json::from_value(json!(uuid(25))).unwrap(),
            name: "Status".to_owned(),
            home: Some(PropertyHome::Database),
        }]),
    };
    assert_eq!(head(&json).unwrap(), expected);
    let PageContent::Whole { blocks } = content else {
        panic!("its content is missing");
    };
    let expected = PagePieces {
        blocks: Some(blocks),
        properties,
        properties_left_out: 0,
        database: database.map(|DatabaseRecord { columns, views }| DatabasePieces {
            columns,
            views,
            left_out: 0,
        }),
        threads,
        comments_left_out: 0,
        is_damaged: false,
    };
    assert_eq!(pieces(&*json, PLENTY).unwrap(), expected);
}

/// What another program has written in another order, or an older one without comments.
#[test]
fn the_order_of_the_fields_does_not_matter() {
    let mut damaged = trip();
    damaged.content = PageContent::Damaged;
    let json: Value = serde_json::from_slice(&record(damaged)).unwrap();
    let fields = json.as_object().unwrap().iter().rev();
    let fields: Vec<_> = fields.filter(|(name, _)| *name != "threads").collect();
    let fields = fields
        .iter()
        .map(|(name, value)| format!("{name:?}: {value}"));
    let json = format!(
        "{{{}, \"further\": [1]}}",
        fields.collect::<Vec<_>>().join(",")
    );
    let found = head(json.as_bytes()).unwrap();
    assert_eq!(
        (found.id, found.database.map(|it| it.len())),
        (page_id(1), Some(1))
    );
    let read = pieces(json.as_bytes(), PLENTY).unwrap();
    let DatabaseRecord { columns, views } = database();
    let expected = PagePieces {
        properties: values(),
        database: Some(DatabasePieces {
            columns,
            views,
            left_out: 0,
        }),
        ..PagePieces::default()
    };
    assert_eq!(read, expected);
}

#[test]
fn a_file_that_ends_early_or_is_something_else_is_damaged() {
    let json = record(trip());
    let threads = json.windows(9).position(|it| it == b"\"threads\"");
    let threads = threads.unwrap();
    for end in (0..json.len()).step_by(7) {
        let part = json.get(..end).unwrap();
        // Whatever it is, it is no panic.
        let _head = head(part);
        let read = pieces(part, PLENTY);
        if end <= threads {
            assert!(!matches!(&read, Ok(pieces) if pieces.blocks.is_some() && !pieces.is_damaged));
        } else {
            // The text of the page is there, and what was said before the damage.
            assert!(matches!(read, Ok(pieces) if pieces.blocks.is_some() && pieces.is_damaged));
        }
    }
    for other in [
        json!([]),
        json!({ "id": page_id(1) }),
        json!({ "content": { "state": "whole" } }),
        json!({ "content": { "blocks": [] } }),
        json!({ "content": { "state": "whole", "blocks": [{ "id": null, "indent": 99 }] } }),
    ] {
        let json = other.to_string();
        let found = head(json.as_bytes());
        assert!(matches!(found, Err(PageNotRead::Damaged(_))), "{json}");
        let read = pieces(json.as_bytes(), PLENTY);
        assert!(matches!(read, Err(PageNotRead::Damaged(_))), "{json}");
    }
}

/// What a later version knows, or somebody has written by hand, costs nobody the rest of the page.
#[test]
fn a_property_that_cannot_be_read_is_counted_and_the_rest_is_there() {
    let mut json: Value = serde_json::from_slice(&record(trip())).unwrap();
    json["properties"][1]["kind"] = json!("formula");
    json["properties"][2] = json!([1, { "a": [{}] }]);
    json["properties"][3]["value"] = json!({ "kind": "checkbox", "ticked": "yes" });
    let views = json["database"]["views"].as_array_mut().unwrap();
    views.push(json!({ "name": "Gantt" }));
    json["database"]["columns"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": uuid(26), "home": "database", "kind": "formula" }));
    json["database"]["layouts"] = json!([{ "columns": [{}] }]);
    let json = json.to_string();
    let read = pieces(json.as_bytes(), PLENTY).unwrap();
    assert!(read.blocks.is_some() && !read.is_damaged);
    let all = values().len();
    // The list in the place of a property is none to count.
    assert_eq!(
        (read.properties.len(), read.properties_left_out),
        (all - 3, 2)
    );
    let database = read.database.unwrap();
    let found = (
        database.columns.len(),
        database.views.len(),
        database.left_out,
    );
    assert_eq!(found, (1, 1, 3));
    assert_eq!(read.threads.len(), 2);
    // It still belongs to the database, whatever it is.
    assert_eq!(head(json.as_bytes()).unwrap().database.unwrap().len(), 2);
}

/// Without room for any of it, whoever reads the report learns how much there was, and that the page is a database.
#[test]
fn what_there_is_no_room_for_is_counted() {
    let json = record(trip());
    let read = |room| PageRecord::read_beside_content(Metered::new(&mut &*json, within(room)));
    let none = read(0);
    assert_eq!(
        (none.properties.len(), none.properties_left_out),
        (0, values().len())
    );
    assert_eq!(none.database.map(|it| it.left_out), Some(2));
    assert_eq!(none.comments_left_out, 6);
    let all = read(1 << 20);
    assert_eq!((all.properties, all.properties_left_out), (values(), 0));
    assert_eq!(
        all.database.map(|it| (it.columns, it.left_out)),
        Some((database().columns, 0))
    );
    assert_eq!((all.blocks, all.threads.len()), (None, 2));
}

/// The bytes are certain only once the archive has said so at their end.
#[test]
fn what_the_archive_takes_back_at_the_end_is_not_given() {
    struct Torn;

    impl Read for Torn {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::InvalidData.into())
        }
    }

    let whole = record(trip());
    let json = whole.as_slice();
    let read = pieces(json.chain(Torn), PLENTY);
    assert!(matches!(read, Err(PageNotRead::Read(_))), "{read:?}");
    // Also if the JSON is broken before that, wherever, or there is no room for all of it.
    let threads = json.windows(9).position(|it| it == b"\"threads\"");
    let end = threads.unwrap() + 40;
    let broken = [json.get(..end).unwrap(), b"}}}", json.get(end..).unwrap()].concat();
    assert!(pieces(&*broken, PLENTY).unwrap().is_damaged);
    let read = pieces(broken.chain(Torn), PLENTY);
    assert!(matches!(read, Err(PageNotRead::Read(_))), "{read:?}");
    // What was said is counted, and nobody is quoted.
    let read = PageRecord::read_beside_content(Metered::new(&mut json.chain(Torn), PLENTY));
    assert_eq!((read.threads.len(), read.comments_left_out), (0, 6));
}

/// Reads this with more and more room, and fails if it ever takes more than that.
fn is_within(json: &str, mut read: impl FnMut(Metered<'_>) -> Result<(), PageNotRead>) {
    let start: String = json.chars().take(120).collect();
    let mut room = 100_000;
    loop {
        let mut found = None;
        let taken = allocation_counter::measure(|| {
            found = Some(read(Metered::new(&mut json.as_bytes(), within(room))));
        });
        assert!(
            taken.bytes_max <= room as u64 + 2_000,
            "{start}: {} of {room}",
            taken.bytes_max
        );
        match found.unwrap() {
            Err(PageNotRead::NoRoom) => room *= 2,
            Ok(()) | Err(PageNotRead::Damaged(_)) => break,
            Err(error) => panic!("{start}: {error}"),
        }
    }
    let most = json.len() * 200;
    assert!(room < most, "{start}: {room} for {}", json.len());
}

/// JSON of which much is made, or was once.
fn hostile() -> [Value; 7] {
    let many: serde_json::Map<String, Value> = (0..50_000)
        .map(|number| (number.to_string(), json!(0)))
        .collect();
    [
        many.into(),
        vec![json!([]); 100_000].into(),
        vec![json!([[], [], {}]); 50_000].into(),
        vec![json!(0); 200_000].into(),
        vec![json!({ "a": "" }); 50_000].into(),
        "x".repeat((1 << 20) + 1).into(),
        "\u{e9}\n".repeat(200_000).into(),
    ]
}

/// Puts more into an object, before everything else.
fn with_more(object: &Value, more: &Value) -> Value {
    let mut with = serde_json::Map::new();
    with.insert("0".to_owned(), more.clone());
    with.extend(object.as_object().unwrap().clone());
    with.into()
}

/// Short JSON can stand for much, so whoever reads it says how much room there is.
#[test]
fn a_page_takes_no_more_memory_than_it_may() {
    let page =
        |blocks: Value| json!({ "content": { "state": "whole", "blocks": blocks } }).to_string();
    let block = |content: Value| json!({ "id": null, "indent": 0, "content": content });
    let paragraph = |text: Value| block(json!({ "type": "paragraph", "text": text }));
    let line_break = json!({ "type": "line_break" });
    let cell = json!({ "kind": "data", "columns": 1, "rows": 1, "text": [] });
    let mut pages = vec![
        page(vec![paragraph(json!([])); 5_000].into()),
        page(vec![block(json!({ "type": "divider" })); 5_000].into()),
        page(json!([paragraph(vec![line_break; 20_000].into())])),
        page(json!([block(
            json!({ "type": "table", "rows": [{ "cells": vec![cell; 10_000] }] })
        )])),
        page(json!([block(
            json!({ "type": "html", "height": null, "text": "a, [b]: {c}\n".repeat(50_000) })
        )])),
        // And what is no page at all.
        page(json!([vec![json!([]); 100_000]])),
    ];
    let thread = serde_json::to_value(thread(1, "Lanterns")).unwrap();
    let (value, database) = (&json!(values())[5], json!(database()));
    let (column, view) = (&database["columns"][0], &database["views"][0]);
    let set = |of: &Value, field: &str, value: Value| {
        let mut other = of.clone();
        other[field] = value;
        other
    };
    let of_properties = |properties: Value, columns: Value, views: Value| {
        json!({
            "properties": properties, "database": { "columns": columns, "views": views },
            "content": { "state": "damaged" },
        })
        .to_string()
    };
    let none = || json!([]);
    let options = vec![value["options"][0].clone(); 5_000];
    pages.push(of_properties(
        vec![value.clone(); 3_000].into(),
        none(),
        none(),
    ));
    pages.push(of_properties(
        json!([set(value, "options", options.clone().into())]),
        none(),
        none(),
    ));
    pages.push(of_properties(
        none(),
        vec![column.clone(); 3_000].into(),
        none(),
    ));
    pages.push(of_properties(
        none(),
        json!([set(column, "options", options.into())]),
        none(),
    ));
    pages.push(of_properties(
        none(),
        none(),
        vec![view.clone(); 1_000].into(),
    ));
    let test = json!({ "is": "empty" });
    for (field, many) in [
        ("filters", vec![test.clone(); 20_000]),
        ("filter_groups", vec![json!({ "filters": [test] }); 10_000]),
        ("sorts", vec![json!({ "field": "title" }); 20_000]),
        ("hidden", vec![json!("a"); 50_000]),
        ("widths", vec![json!({ "width": 40 }); 20_000]),
    ] {
        pages.push(of_properties(
            none(),
            none(),
            json!([set(view, field, many.into())]),
        ));
    }
    for more in hostile() {
        let (value, column, view) = (
            with_more(value, &more),
            with_more(column, &more),
            with_more(view, &more),
        );
        pages.push(of_properties(
            json!([value, value]),
            json!([column]),
            json!([view, view]),
        ));
        // What no version knows, wherever it is.
        pages.push(
            json!({ "content": { "0": more, "state": "damaged" }, "further": more }).to_string(),
        );
        pages.push(page(json!([block(with_more(
            &json!({ "type": "divider" }),
            &more
        ))])));
        let threads = json!([thread, with_more(&thread, &more), thread]);
        let page = json!({ "content": { "state": "damaged" }, "threads": threads });
        pages.push(page.to_string());
    }
    for json in pages {
        is_within(&json, |json| PageRecord::read_pieces(json).map(drop));
        is_within(&json, |json| {
            let _read = PageRecord::read_beside_content(json);
            Ok(())
        });
    }
}

/// The same for what is read before anything is known of the pages.
#[test]
fn what_an_export_says_of_its_pages_takes_no_more_memory_than_it_may() {
    let head: Value = serde_json::from_slice(&record(trip())).unwrap();
    let archive = unpacked(&written(&Setting::new(ExportFormat::Markdown), &[trip()]));
    let manifest: Value = serde_json::from_slice(&archive.last().unwrap().1).unwrap();
    let file = &head["files"][0];
    let (space, person) = (&manifest["spaces"][0], &manifest["people"][0]);
    let gone =
        json!({ "why": "gone", "page_id": page_id(1), "title": "", "path": "", "file": null });
    let set = |of: &Value, field: &str, value: Value| {
        let mut other = of.clone();
        other[field] = value;
        other
    };
    let mut heads = vec![
        set(&head, "files", vec![file.clone(); 3_000].into()),
        set(&head, "tags", vec![json!(page_id(1)); 20_000].into()),
        set(&head, "other_names", vec!["a"; 100_000].into()),
    ];
    let mut manifests = vec![
        set(&manifest, "spaces", vec![space.clone(); 3_000].into()),
        set(&manifest, "people", vec![person.clone(); 5_000].into()),
        set(&manifest, "left_out", vec![gone; 5_000].into()),
    ];
    for more in hostile() {
        heads.push(with_more(&head, &more));
        heads.push(set(
            &head,
            "placement",
            with_more(&head["placement"], &more),
        ));
        heads.push(set(&head, "files", json!([with_more(file, &more), file])));
        heads.push(set(&head, "properties", json!([more, { "a": more }])));
        let column = with_more(&head["database"]["columns"][0], &more);
        heads.push(set(
            &head,
            "database",
            with_more(&json!({ "columns": [column], "views": [more] }), &more),
        ));
        manifests.push(with_more(&manifest, &more));
        let exported = with_more(&manifest["exported"], &more);
        manifests.push(set(&manifest, "exported", exported));
        let kind = set(space, "kind", with_more(&space["kind"], &more));
        manifests.push(set(&manifest, "spaces", json!([kind, space])));
    }
    for head in heads {
        is_within(&head.to_string(), |json| {
            PageRecord::read_head(json).map(drop)
        });
    }
    for manifest in manifests {
        is_within(&manifest.to_string(), |json| Manifest::read(json).map(drop));
        is_within(&manifest.to_string(), |json| {
            let _is_newer = Manifest::is_newer(json);
            Ok(())
        });
    }
}

/// What was said about a page can be a hundred times what is on it. Where there is no room for all of it, the text comes.
#[test]
fn a_page_with_more_threads_than_there_is_room_for_keeps_its_text() {
    let mut page = trip();
    page.threads = (1..=400)
        .map(|number| thread(number, &"word ".repeat(200)))
        .collect();
    let json = record(page);
    let room = within(400_000);
    let wanted = pieces(&*json, room);
    assert!(matches!(wanted, Err(PageNotRead::NoRoom)), "{wanted:?}");
    let room = PageRoom {
        is_last: true,
        ..room
    };
    let read = pieces(&*json, room).unwrap();
    assert!(read.blocks.is_some_and(|blocks| !blocks.is_empty()));
    assert!(
        (1..400).contains(&read.threads.len()),
        "{}",
        read.threads.len()
    );
    // Whoever reads the report learns of each of the others.
    assert_eq!(read.comments_left_out, (400 - read.threads.len()) * 3);
    let none = PageRecord::read_beside_content(Metered::new(&mut &*json, within(0)));
    assert_eq!((none.threads.len(), none.comments_left_out), (0, 1_200));
}
