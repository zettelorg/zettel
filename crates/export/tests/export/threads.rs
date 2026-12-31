//! The threads of comments on a page: in its file for Zettel, and nowhere else in the archive.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use utoipa::PartialSchema;
use zettel_api::{
    Block, CommentAuthor, CommentBody, CommentSaid, ExportFormat, ThreadAnchor, ThreadStatus,
};
use zettel_export::{ArchiveError, Manifest, PageRecord, ThreadRecord};

use crate::support::{Setting, Sheet, page_id, person, texts, unpacked, written};

/// One block of every kind. Some words of its paragraph have the comment that the second thread is about.
const GOLDEN: &str = include_str!("../../../api/src/blocks_golden.json");

const ANA: u128 = 0x0190_b2f0_7c3a_7e4b_9a51_0242_ac12_0009;
const BEN: u128 = 0x0190_b2f0_7c3a_7e4b_9a51_0242_ac12_0010;
const CLEO: u128 = 0x0190_b2f0_7c3a_7e4b_9a51_0242_ac12_0011;

fn uuid(number: u128) -> String {
    uuid::Uuid::from_u128(number).to_string()
}

/// Threads of every kind, with comments of every kind, as the API gives them to a reader.
fn examples() -> Vec<ThreadRecord> {
    let at = "2026-12-27T10:00:00.000000Z";
    let ana = json!({ "user_id": uuid(ANA), "display_name": "Ana" });
    let ben = json!({ "user_id": uuid(BEN), "display_name": "Ben" });
    let by = |person: &Value, through: Value| json!({ "kind": "person", "person": person, "through": through });
    let said = |words: &str| json!({ "kind": "text", "text": [{ "type": "text", "text": words, "marks": [] }], "markdown": words });
    let (cleo, other) = (uuid(CLEO), uuid(2));
    let asks_cleo = json!({ "kind": "text", "text": [
        { "type": "text", "text": "Lanterns for ", "marks": [{ "type": "bold" }] },
        { "type": "mention", "id": null, "user_id": cleo },
        { "type": "line_break" },
        { "type": "page_link", "page_id": other },
    ], "markdown": format!("**Lanterns for** [@Cleo](zettel:user/{cleo})\\\n[Other](zettel:page/{other})") });
    let threads = json!([
        {
            "id": uuid(0xa0),
            "anchor": { "kind": "page" },
            "status": { "state": "open" },
            "comments": [
                { "id": uuid(0xc1), "by": by(&ana, Value::Null), "said": asks_cleo, "created_at": at, "edited_at": at },
                { "id": uuid(0xc2), "by": { "kind": "gone" }, "said": said("Whistles too"), "created_at": at, "edited_at": null },
                { "id": uuid(0xc3), "by": by(&ben, json!({ "kind": "mcp", "token": "Helper" })), "said": { "kind": "unreadable" }, "created_at": at, "edited_at": null },
            ],
        },
        {
            "id": "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1",
            "anchor": { "kind": "text", "quote": "all" },
            "status": { "state": "resolved", "by": ben, "at": at },
            "comments": [
                { "id": uuid(0xc4), "by": by(&ana, Value::Null), "said": said("Spyglass"), "created_at": at, "edited_at": null },
            ],
        },
        {
            "id": uuid(0xa2),
            "anchor": { "kind": "detached", "quote": null },
            "status": { "state": "resolved", "by": null, "at": at },
            "comments": [
                { "id": uuid(0xc5), "by": by(&ben, json!({ "kind": "rest", "token": null })), "said": said("Compass"), "created_at": at, "edited_at": null },
            ],
        },
    ]);
    serde_json::from_value(threads).unwrap()
}

/// The words of the comments and of what they are about, which no page of the archive may show.
const WORDS: [&str; 5] = ["Lanterns", "Whistles", "Spyglass", "Compass", "Helper"];

/// The kinds that a type has, by the schema that the API publishes: not by a list of this test.
fn kinds<T: PartialSchema>(tag: &str) -> BTreeSet<String> {
    let schema = serde_json::to_value(T::schema()).unwrap();
    let kind = |of: &Value| of["properties"][tag]["enum"][0].as_str().map(str::to_owned);
    let kinds: BTreeSet<String> = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(kind)
        .collect();
    assert!(kinds.len() >= 2, "{schema}");
    kinds
}

/// Every value that the examples have at `tag` of what `part` takes out of a thread.
fn shown(part: impl Fn(&Value) -> Vec<Value>, tag: &str) -> BTreeSet<String> {
    let threads = serde_json::to_value(examples()).unwrap();
    let parts = threads.as_array().unwrap().iter().flat_map(part);
    parts
        .filter_map(|part| part[tag].as_str().map(str::to_owned))
        .collect()
}

fn sheets() -> Vec<Sheet> {
    let blocks: Vec<Block> = serde_json::from_str(GOLDEN).unwrap();
    let mut trip = Sheet::new(1, None, "Trip", blocks);
    trip.threads = examples();
    trip.mentioned = vec![person(CLEO, "Cleo")];
    let other = Sheet::new(2, None, "Other", Vec::new());
    vec![trip, other]
}

/// A new kind of anchor, of state, of author or of what a comment says has to get its example here: an export
/// that has never written one is not known to write it.
#[test]
fn there_is_an_example_of_every_kind_of_thread_and_comment() {
    let of_comments = |field: &'static str| {
        move |thread: &Value| {
            let comments = thread["comments"].as_array().unwrap();
            comments
                .iter()
                .map(|comment| comment[field].clone())
                .collect()
        }
    };
    let of_thread = |field: &'static str| move |thread: &Value| vec![thread[field].clone()];
    assert_eq!(
        shown(of_thread("anchor"), "kind"),
        kinds::<ThreadAnchor>("kind")
    );
    assert_eq!(
        shown(of_thread("status"), "state"),
        kinds::<ThreadStatus>("state")
    );
    assert_eq!(
        shown(of_comments("by"), "kind"),
        kinds::<CommentAuthor>("kind")
    );
    assert_eq!(
        shown(of_comments("said"), "kind"),
        kinds::<CommentSaid>("kind")
    );
}

#[test]
fn the_threads_of_a_page_are_in_its_file_for_zettel_and_read_back() {
    for format in [ExportFormat::Markdown, ExportFormat::Html] {
        let archive = written(&Setting::new(format), &sheets());
        let entries = unpacked(&archive);
        let entry = |page: u128| {
            let name = format!("zettel/pages/{}.json", page_id(page).0);
            let found = entries.iter().find(|(entry, _)| *entry == name);
            &found.unwrap().1
        };
        let record = serde_json::from_slice::<PageRecord>(entry(1)).unwrap();
        assert_eq!(record.threads, examples());
        // Written thread by thread, it is what it would be in one piece.
        assert_eq!(*entry(1), serde_json::to_vec(&record).unwrap());
        // The mark of the comment in the text has the id of its thread.
        let blocks = serde_json::to_string(&record.content).unwrap();
        assert!(blocks.contains(&record.threads[1].id.0.to_string()));

        let other = serde_json::from_slice::<PageRecord>(entry(2)).unwrap();
        assert!(other.threads.is_empty());
        assert!(entry(2).ends_with(b"\"threads\":[]}"));
        // A server that exported no comments, as 0.1.1 did although it had them, wrote the same file without the
        // field. It reads, with no threads in it, and only the version in its manifest says why.
        let mut older: serde_json::Value = serde_json::from_slice(entry(2)).unwrap();
        older.as_object_mut().unwrap().remove("threads").unwrap();
        let older = serde_json::to_vec(&older).unwrap();
        assert_eq!(serde_json::from_slice::<PageRecord>(&older).unwrap(), other);

        // Whoever wrote, resolved or is mentioned is among the people, and nobody is there for a comment of
        // somebody who is gone.
        let manifest = texts(&archive);
        let manifest =
            serde_json::from_slice::<Manifest>(manifest["zettel/export.json"].as_bytes()).unwrap();
        let people: BTreeSet<&str> = manifest
            .people
            .iter()
            .map(|person| person.display_name.as_str())
            .collect();
        assert_eq!(people, BTreeSet::from(["Ana", "Ben", "Cleo"]));
    }
}

/// The releases up to 0.2.2 wrote what a comment says only as the pieces of its line.
#[test]
fn an_archive_without_the_markdown_of_its_comments_is_read() {
    let archive = written(&Setting::new(ExportFormat::Markdown), &sheets());
    let name = format!("zettel/pages/{}.json", page_id(1).0);
    let entries = unpacked(&archive);
    let (_, entry) = entries.iter().find(|(entry, _)| *entry == name).unwrap();
    let mut older: Value = serde_json::from_slice(entry).unwrap();
    let mut left_out = 0;
    for thread in older["threads"].as_array_mut().unwrap() {
        for comment in thread["comments"].as_array_mut().unwrap() {
            let said = comment["said"].as_object_mut().unwrap();
            left_out += usize::from(said.remove("markdown").is_some());
        }
    }
    assert_eq!(left_out, 4);
    let read = serde_json::from_slice::<PageRecord>(&serde_json::to_vec(&older).unwrap()).unwrap();
    let lines = |threads: &[ThreadRecord]| -> Vec<Option<CommentBody>> {
        let comments = threads.iter().flat_map(|thread| &thread.comments);
        let said = comments.map(|comment| match &comment.said {
            CommentSaid::Text { text, .. } => Some(text.clone()),
            CommentSaid::Unreadable => None,
        });
        said.collect()
    };
    assert_eq!(lines(&read.threads), lines(&examples()));
}

/// Markdown and HTML are the page. What is said about it is for Zettel alone.
#[test]
fn no_page_of_the_archive_shows_a_comment() {
    for format in [ExportFormat::Markdown, ExportFormat::Html] {
        let archive = written(&Setting::new(format), &sheets());
        for (name, text) in texts(&archive) {
            let is_for_zettel = name == format!("zettel/pages/{}.json", page_id(1).0);
            for word in WORDS {
                assert_eq!(text.contains(word), is_for_zettel, "{word} in {name}");
            }
        }
    }
}

/// A thread is written only after a page that said so, and that page is ended before anything else begins.
#[test]
fn threads_have_their_place_after_their_page() {
    let (setting, sheets) = (Setting::new(ExportFormat::Markdown), sheets());
    let examples = examples();
    let [thread, ..] = examples.as_slice() else {
        panic!("no example");
    };
    let mut archive = setting.archive(&sheets);
    let no_page = archive.thread(thread).unwrap_err();
    assert!(matches!(no_page, ArchiveError::NoThreads), "{no_page}");
    assert!(matches!(
        archive.threads_end().unwrap_err(),
        ArchiveError::NoThreads
    ));

    let (first, _) = archive.plan().at(0).unwrap();
    let (second, _) = archive.plan().at(1).unwrap();
    archive.page(first, sheets[0].data()).unwrap();
    archive.thread(thread).unwrap();
    // Its file for Zettel is still open.
    let open = archive.page(second, sheets[1].data()).unwrap_err();
    assert!(matches!(open, ArchiveError::ThreadsOpen), "{open}");
    assert!(matches!(
        archive.close().unwrap_err(),
        ArchiveError::ThreadsOpen
    ));
    archive.threads_end().unwrap();
    archive.page(second, sheets[1].data()).unwrap();
    // The other page said that it has none.
    assert!(matches!(
        archive.thread(thread).unwrap_err(),
        ArchiveError::NoThreads
    ));
}
