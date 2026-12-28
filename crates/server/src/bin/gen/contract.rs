//! What the editor in the browser has to agree on with the server, as data for the tests there: the
//! schema of a document, which addresses a link may have, the frames of a page's socket, and pages as the
//! server writes them.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde::Serialize;
use serde_json::{Value, json};
use zettel_api::{Block, href_cases};
use zettel_doc::blocks::{read, write};
use zettel_doc::engine::{ClientId, DocEngine as _, Edit, OctoEngine};
use zettel_doc::schema::{describe, engine_config};

/// Every frame on the socket of a page, in bytes and in words. The tests of `zettel-collab` keep it, and the
/// browser's side of the socket is tested with the same.
const FRAMES: &str = include_str!("../../../../collab/tests/frames.json");

/// The files, by name.
pub(crate) fn render() -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::from([
        ("doc-schema.json".to_owned(), pretty(&describe())?),
        ("hrefs.json".to_owned(), pretty(&href_cases())?),
        ("frames.json".to_owned(), FRAMES.to_owned()),
    ]);
    for (number, (name, blocks)) in example_pages().into_iter().enumerate() {
        let blocks: Vec<Block> =
            serde_json::from_value(blocks).with_context(|| format!("the page {name}"))?;
        // Each under an id of its own, so that a test can put several into one document. Not a random
        // one: the bytes have to be the same every time.
        let client = ClientId::new(u64::try_from(number)? + 1).context("a client id")?;
        files.insert(format!("rust-{name}.json"), page(client, &blocks)?);
    }
    Ok(files)
}

fn pretty(value: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)? + "\n")
}

/// How often a page is written. The engine keeps what a mark holds in a map without an order, so the two
/// colors of a text come out one way or the other. The file has the same one every time.
const TRIES: usize = 64;

/// The blocks of a page, and the update that puts them into an empty document.
fn page(client: ClientId, blocks: &[Block]) -> Result<String> {
    let mut updates = Vec::new();
    for _ in 0..TRIES {
        updates.push(update(client, blocks)?);
    }
    let update = updates.into_iter().min().context("no update")?;
    let mut page = json!({ "blocks": blocks, "update": BASE64_STANDARD.encode(update) });
    // Whether `serde_json` keeps the order of fields depends on what else is built with it.
    page.sort_all_objects();
    pretty(&page)
}

fn update(client: ClientId, blocks: &[Block]) -> Result<Vec<u8>> {
    let mut document = OctoEngine::create(client, engine_config())?;
    let nodes = write(blocks)?;
    document.edit(document.revision(), &Edit::ReplaceAll { nodes })?;
    ensure!(
        read(&document.tree()?) == blocks,
        "the page is not written in the one form that is read: {blocks:?}"
    );
    Ok(document.encode_snapshot()?.into_bytes())
}

/// Pages that have everything that can be written, once at least.
fn example_pages() -> [(&'static str, Value); 2] {
    const PAGE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
    const FILE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120003";
    const PERSON: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120001";
    let words = |text: &str| json!([{ "type": "text", "text": text, "marks": [] }]);
    let with = |text: &str, mark: Value| json!({ "type": "text", "text": text, "marks": [mark] });
    let cell = |kind: &str, columns: u8, text: Value| json!({ "kind": kind, "columns": columns, "rows": 1, "text": text });
    let every_block = [
        (
            0,
            json!({ "type": "heading", "level": "one", "text": words("A page of everything") }),
        ),
        (
            0,
            json!({ "type": "paragraph", "text": words("With an emoji 👩‍💻, and an empty line.") }),
        ),
        (0, json!({ "type": "paragraph", "text": [] })),
        (0, json!({ "type": "bulleted", "text": words("Milk") })),
        (
            1,
            json!({ "type": "numbered", "start": 3, "text": words("Three") }),
        ),
        (
            1,
            json!({ "type": "numbered", "start": null, "text": words("Four") }),
        ),
        (
            0,
            json!({ "type": "todo", "state": "done", "text": words("Book the train") }),
        ),
        (
            1,
            json!({ "type": "todo", "state": "open", "text": words("Pack") }),
        ),
        (0, json!({ "type": "toggle", "text": words("More") })),
        (
            1,
            json!({ "type": "quote", "text": words("Somebody said so") }),
        ),
        (
            0,
            json!({ "type": "callout", "icon": "💡", "color": "amber", "text": words("Mind the step") }),
        ),
        (
            0,
            json!({ "type": "code", "language": "rust", "text": "fn main() {\n}\n" }),
        ),
        (
            0,
            json!({ "type": "html", "height": 240, "text": "<h1>Trip</h1>\n<script>\n</script>" }),
        ),
        (0, json!({ "type": "divider" })),
        (
            0,
            json!({ "type": "image", "file_id": FILE, "alt": "A lighthouse", "width": 50 }),
        ),
        (
            0,
            json!({ "type": "image", "file_id": null, "alt": "", "width": null }),
        ),
        (
            0,
            json!({ "type": "file", "file_id": FILE, "name": "report.pdf" }),
        ),
        (0, json!({ "type": "page_link", "page_id": PAGE })),
        (
            0,
            json!({ "type": "table", "rows": [
            { "cells": [cell("header", 1, words("Name")), cell("header", 1, words("Age"))] },
            { "cells": [cell("data", 2, json!([]))] },
        ] }),
        ),
    ];
    let every_block = every_block.into_iter().enumerate();
    let every_block = every_block
        .map(|(number, (indent, content))| block(&format!("b{number}"), indent, content));
    let inline = json!([
        with("bold", json!({ "type": "bold" })),
        with("italic", json!({ "type": "italic" })),
        with("underline", json!({ "type": "underline" })),
        with("strike", json!({ "type": "strike" })),
        with("code", json!({ "type": "code" })),
        with("link", json!({ "type": "link", "href": "https://example.org" })),
        with("color", json!({ "type": "color", "text": "rose", "background": "blue" })),
        { "type": "line_break" },
        { "type": "mention", "id": "m1", "user_id": PERSON },
        { "type": "page_link", "page_id": PAGE },
    ]);
    let paragraph = json!({ "type": "paragraph", "text": inline });
    [
        ("every-block", every_block.collect()),
        ("inline", json!([block("i1", 0, paragraph)])),
    ]
}

fn block(id: &str, indent: u8, content: Value) -> Value {
    json!({ "id": id, "indent": indent, "content": content })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node or a mark that is new in the schema has to be on one of the pages, or nobody would notice
    /// that the editor cannot open it.
    #[test]
    fn everything_that_can_be_written_is_on_a_page() {
        let mut found = String::new();
        for (_, blocks) in example_pages() {
            let blocks: Vec<Block> = serde_json::from_value(blocks).unwrap();
            found += &format!("{:?}", write(&blocks).unwrap());
        }
        let schema = describe();
        let nodes = schema.nodes.keys().filter(|name| **name != "doc");
        // A comment can only be read.
        let marks = schema.marks.keys().filter(|name| **name != "comment");
        for name in nodes.chain(marks) {
            assert!(found.contains(&format!("\"{name}\"")), "{name}: {found}");
        }
    }

    #[test]
    fn the_files_are_the_same_every_time() {
        let first = render().unwrap();
        for _ in 0..5 {
            assert_eq!(render().unwrap(), first);
        }
    }
}
