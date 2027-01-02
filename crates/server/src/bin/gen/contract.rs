//! What the editor in the browser has to agree on with the server, as data for the tests there: the
//! schema of a document, which addresses a link may have, which of them can be in a frame, the frames of a page's socket, and pages as the
//! server writes them.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde::Serialize;
use serde_json::{Value, json};
use zettel_api::{Block, Inline, Mark, ThreadId, href_cases};
use zettel_doc::blocks::{COMMENT_RANGE, canonical_line, comment_mark, lines_mut, read, write};
use zettel_doc::embeds::embed_cases;
use zettel_doc::engine::{ClientId, DocEngine as _, Edit, OctoEngine, TextRange};
use zettel_doc::schema::{describe, engine_config};

#[path = "help_cases.rs"]
mod help_cases;

/// Every frame on the socket of a page, in bytes and in words. The tests of `zettel-collab` keep it, and the
/// browser's side of the socket is tested with the same.
const FRAMES: &str = include_str!("../../../../collab/tests/frames.json");

/// The files, by name.
pub(crate) fn render() -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::from([
        ("doc-schema.json".to_owned(), pretty(&describe())?),
        ("hrefs.json".to_owned(), pretty(&href_cases())?),
        ("embeds.json".to_owned(), pretty(&embed_cases())?),
        ("frames.json".to_owned(), FRAMES.to_owned()),
    ]);
    files.insert("text-help.json".to_owned(), help_cases::render()?);
    let pages = example_pages();
    // Each under an id of its own, so that a test can put several into one document. Not a random one:
    // the bytes have to be the same every time.
    let client = |number: usize| ClientId::new(u64::try_from(number).ok()?);
    let last = client(pages.len() + 1).context("a client id")?;
    for (number, (name, blocks)) in pages.into_iter().enumerate() {
        let blocks: Vec<Block> =
            serde_json::from_value(blocks).with_context(|| format!("the page {name}"))?;
        let own = client(number + 1).context("a client id")?;
        files.insert(format!("rust-{name}.json"), page(own, &blocks, None)?);
        if name == COMMENTED {
            let thread: ThreadId = serde_json::from_value(json!(THREAD))?;
            let commented = page(last, &blocks, Some(thread))?;
            files.insert("rust-commented.json".to_owned(), commented);
        }
    }
    Ok(files)
}

/// The page that is there a second time, with a comment from its first letter to its last. It has code
/// between its lines, which takes no mark: an editor would delete it.
const COMMENTED: &str = "every-block";
const THREAD: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120004";

fn pretty(value: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)? + "\n")
}

/// How often a page is written. The engine keeps what a mark holds in a map without an order, so the two
/// colors of a text come out one way or the other. The file has the same one every time.
const TRIES: usize = 64;

/// The blocks of a page, and the update that puts them into an empty document. With a thread, the server
/// then puts the mark of its comment on all of the page, and the blocks are what is read after that.
fn page(client: ClientId, blocks: &[Block], thread: Option<ThreadId>) -> Result<String> {
    let mut pages = Vec::new();
    for _ in 0..TRIES {
        pages.push(update(client, blocks, thread)?);
    }
    let (update, blocks) = pages
        .into_iter()
        .min_by(|a, b| a.0.cmp(&b.0))
        .context("no update")?;
    let mut page = json!({ "blocks": blocks, "update": BASE64_STANDARD.encode(update) });
    // Whether `serde_json` keeps the order of fields depends on what else is built with it.
    page.sort_all_objects();
    pretty(&page)
}

fn update(
    client: ClientId,
    blocks: &[Block],
    thread: Option<ThreadId>,
) -> Result<(Vec<u8>, Vec<Block>)> {
    let mut document = OctoEngine::create(client, engine_config())?;
    let nodes = write(blocks)?;
    document.edit(document.revision(), &Edit::ReplaceAll { nodes })?;
    ensure!(
        read(&document.tree()?) == blocks,
        "the page is not written in the one form that is read: {blocks:?}"
    );
    if let Some(thread) = thread {
        let edit = Edit::AddMark {
            range: TextRange::everything(),
            mark: comment_mark(thread),
            most: COMMENT_RANGE,
            beside: zettel_doc::engine::Beside::Every,
        };
        document.edit(document.revision(), &edit)?;
    }
    let read = read(&document.tree()?);
    ensure!(
        without_comments(&read) == blocks,
        "a comment changed more of the page than its marks: {read:?}"
    );
    Ok((document.encode_snapshot()?.into_bytes(), read))
}

/// The blocks without the marks of comments, which is all that a comment may add to a page.
fn without_comments(blocks: &[Block]) -> Vec<Block> {
    let mut blocks = blocks.to_vec();
    let lines = blocks
        .iter_mut()
        .flat_map(|block| lines_mut(&mut block.content));
    for line in lines {
        for inline in line.iter_mut() {
            if let Inline::Text { marks, .. } = inline {
                marks.retain(|mark| !matches!(mark, Mark::Comment { .. }));
            }
        }
        *line = canonical_line(line);
    }
    blocks
}

/// Pages that have everything that can be written, once at least.
fn example_pages() -> [(&'static str, Value); 2] {
    const PAGE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
    const FILE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120003";
    const PERSON: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120001";
    const VIEW: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120005";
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
            json!({ "type": "code", "language": "rust", "long_lines": "wrap", "text": "fn main() {\n}\n" }),
        ),
        (
            0,
            json!({ "type": "html", "height": 240, "text": "<h1>Trip</h1>\n<script>\n</script>" }),
        ),
        (0, json!({ "type": "divider" })),
        (
            0,
            json!({ "type": "image", "file_id": FILE, "alt": "A lighthouse", "width": 50, "align": "center" }),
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
        (0, json!({ "type": "contents" })),
        (
            0,
            json!({ "type": "database", "page_id": PAGE, "view_id": VIEW }),
        ),
        (
            0,
            json!({ "type": "database", "page_id": PAGE, "view_id": null }),
        ),
        (
            0,
            json!({ "type": "code", "language": "math", "text": "x^2" }),
        ),
        (
            0,
            json!({ "type": "link_preview", "text": [{
                "type": "text", "text": "Our plan for June",
                "marks": [{ "type": "link", "href": "https://example.org/trip" }],
            }] }),
        ),
        (
            1,
            json!({ "type": "embed", "text": [{
                "type": "text", "text": "https://vimeo.com/76979871",
                "marks": [{ "type": "link", "href": "https://vimeo.com/76979871" }],
            }] }),
        ),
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
        with("x^2", json!({ "type": "math" })),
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
