//! The file of a page, read piece by piece from an archive that anybody can have written.

use std::io::{self, Read};

use serde_json::{Value, json};
use zettel_api::{Block, ExportFormat};
use zettel_export::{PageContent, PageNotRead, PagePieces, PageRecord, PageRoom};

use crate::support::{Setting, Sheet, file_id, page_id, thread, unpacked, written};

const GOLDEN: &str = include_str!("../../../api/src/blocks_golden.json");
const PLENTY: PageRoom = within(512 << 20);

const fn within(room: usize) -> PageRoom {
    PageRoom {
        kept: room,
        all: room,
        is_last: false,
    }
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
    trip
}

/// What is read in pieces is what is read at once, by the types that wrote it.
#[test]
fn a_page_is_the_same_in_pieces() {
    let json = record(trip());
    let whole = PageRecord::read(&json).unwrap();
    let head = PageRecord::read_head(&*json).unwrap();
    assert_eq!((head.id, &head.path), (whole.id, &whole.path));
    assert_eq!((head.space_id, head.parent_id), (whole.space_id, None));
    assert_eq!((&head.title, &head.icon), (&whole.title, &whole.icon));
    assert_eq!(head.other_names, whole.other_names);
    let times = (whole.created_at, whole.updated_at);
    assert_eq!((head.created_at, head.updated_at), times);
    assert_eq!((head.tags, head.files), (whole.tags, whole.files));
    let PageContent::Whole { blocks } = whole.content else {
        panic!("its content is missing");
    };
    let expected = PagePieces {
        blocks: Some(blocks),
        threads: whole.threads,
        lacks_threads: false,
    };
    assert_eq!(PageRecord::read_pieces(&*json, PLENTY).unwrap(), expected);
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
    assert_eq!(
        PageRecord::read_head(json.as_bytes()).unwrap().id,
        page_id(1)
    );
    let pieces = PageRecord::read_pieces(json.as_bytes(), PLENTY).unwrap();
    assert_eq!(pieces, PagePieces::default());
}

#[test]
fn a_file_that_ends_early_or_is_something_else_is_damaged() {
    let json = record(trip());
    let threads = json.windows(9).position(|it| it == b"\"threads\"");
    let threads = threads.unwrap();
    for end in (0..json.len()).step_by(7) {
        let part = json.get(..end).unwrap();
        // Whatever it is, it is no panic.
        let _head = PageRecord::read_head(part);
        let read = PageRecord::read_pieces(part, PLENTY);
        if end <= threads {
            assert!(
                !matches!(&read, Ok(pieces) if pieces.blocks.is_some() && !pieces.lacks_threads)
            );
        } else {
            // The text of the page is there, and what was said before the damage.
            assert!(matches!(read, Ok(pieces) if pieces.blocks.is_some() && pieces.lacks_threads));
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
        let head = PageRecord::read_head(json.as_bytes());
        assert!(matches!(head, Err(PageNotRead::Damaged(_))), "{json}");
        let pieces = PageRecord::read_pieces(json.as_bytes(), PLENTY);
        assert!(matches!(pieces, Err(PageNotRead::Damaged(_))), "{json}");
    }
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

    let json = record(trip());
    let read = PageRecord::read_pieces(json.chain(Torn), PLENTY);
    assert!(matches!(read, Err(PageNotRead::Read(_))), "{read:?}");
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
    for json in [
        page(vec![paragraph(json!([])); 5_000].into()),
        page(vec![block(json!({ "type": "divider" })); 5_000].into()),
        page(json!([paragraph(vec![line_break; 20_000].into())])),
        page(json!([block(
            json!({ "type": "table", "rows": [{ "cells": vec![cell; 10_000] }] })
        )])),
        page(json!([block(
            json!({ "type": "html", "height": null, "text": "a, [b]: {c}\n".repeat(50_000) })
        )])),
        // What no version knows is passed over.
        json!({ "further": vec![json!([[], [], {}]); 50_000], "content": { "state": "damaged" } })
            .to_string(),
        // And what is no page at all.
        page(json!([vec![json!([]); 100_000]])),
    ] {
        let start: String = json.chars().take(120).collect();
        let mut room = 100_000;
        loop {
            let mut read = None;
            let taken = allocation_counter::measure(|| {
                read = Some(PageRecord::read_pieces(json.as_bytes(), within(room)));
            });
            assert!(
                taken.bytes_max <= room as u64 + 50_000,
                "{start}: {} of {room}",
                taken.bytes_max
            );
            match read.unwrap() {
                Err(PageNotRead::NoRoom) => room *= 2,
                Ok(_) | Err(PageNotRead::Damaged(_)) => break,
                Err(error) => panic!("{start}: {error}"),
            }
        }
        assert!(
            room < json.len() * 200,
            "{start}: {room} for {}",
            json.len()
        );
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
    let wanted = PageRecord::read_pieces(&*json, room);
    assert!(matches!(wanted, Err(PageNotRead::NoRoom)), "{wanted:?}");
    let room = PageRoom {
        is_last: true,
        ..room
    };
    let read = PageRecord::read_pieces(&*json, room).unwrap();
    assert!(read.blocks.is_some_and(|blocks| !blocks.is_empty()));
    assert!(read.lacks_threads);
    assert!(
        (1..400).contains(&read.threads.len()),
        "{}",
        read.threads.len()
    );
}
