//! Which attachments are copies, and how much is read to find that out.

use anyhow::Result;
use zettel_db::imports::NewItemState;
use zettel_test_support::trilium::{TriliumNote, export};

use super::super::super::testing::{Found, read};

/// A note that shows `shown`, and has these others.
fn note(id: &str, shown: &[u8], others: &[(&str, &[u8])]) -> TriliumNote {
    let (file, html) = (
        format!("{id}shown"),
        format!("<img src=\"{{file:{id}shown}}\">"),
    );
    let note = TriliumNote::text(id, "Note", &html).attach(&file, &file, "image", shown);
    others.iter().fold(note, |note, (id, bytes)| {
        note.attach(id, id, "image", bytes)
    })
}

fn copies_of(found: &Found, id: &str) -> Vec<String> {
    let item = found.items.iter().find(|item| item.source_id == id);
    let read = item.and_then(|item| found.read(item));
    read.map(|read| read.copies.clone()).unwrap_or_default()
}

/// These two have the same length and the same checksum. A picture of its own must not go for that.
#[test]
fn an_equal_checksum_is_no_proof() -> Result<()> {
    let one = note(
        "one",
        b"plumless",
        &[("other", b"buckeroo"), ("same", b"plumless")],
    );
    let found = read(export(&[one])?)?;
    assert_eq!(copies_of(&found, "one"), ["same"]);
    Ok(())
}

#[test]
fn a_copy_is_what_has_the_same_bytes_as_something_on_the_page() -> Result<()> {
    let one = note(
        "one",
        b"a picture",
        &[
            ("same1", b"a picture"),
            // As long, and another one.
            ("other", b"a pasture"),
            ("same2", b"a picture"),
            ("longer", b"a picture that is longer"),
        ],
    );
    // What is on another page is no reason to leave it out.
    let two = note("two", b"something else", &[("elsewhere", b"a picture")]);
    let damaged =
        note("three", b"the third", &[]).attach_damaged("torn", "torn", "image", b"the thirds");
    let embedded = "<p><img src=\"data:image/png;base64,iVBORw0KGgo=\"></p>";
    let embedded = TriliumNote::text("four", "Note", embedded).attach(
        "pasted",
        "pasted",
        "image",
        b"\x89PNG\r\n\x1a\n",
    );
    let found = read(export(&[one, two, damaged, embedded])?)?;
    assert_eq!(copies_of(&found, "one"), ["same1", "same2"]);
    assert!(copies_of(&found, "two").is_empty());
    assert!(copies_of(&found, "three").is_empty());
    assert_eq!(copies_of(&found, "four"), ["pasted"]);
    // All of them are still among those that the note has.
    let own = found.items.iter().find_map(|item| match &item.state {
        NewItemState::Pending { attachments, .. } if item.source_id == "one" => {
            Some(attachments.len())
        }
        NewItemState::Pending { .. } | NewItemState::Skipped(_) | NewItemState::CloneOf(_) => None,
    });
    assert_eq!(own, Some(5));
    Ok(())
}
