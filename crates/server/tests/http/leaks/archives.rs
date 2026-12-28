//! What an export says: the names of its entries, and what is in each of them.

use std::collections::BTreeSet;
use std::io::{Cursor, Read as _};

use anyhow::{Context as _, Result, ensure};
use axum::http::StatusCode;
use uuid::Uuid;
use zip::ZipArchive;

use super::known::MARKS;

/// Where an export keeps each page as Zettel reads it.
const PAGES: &str = "zettel/pages/";

/// An entry of an archive: its name and its bytes.
type Entry = (String, Vec<u8>);

/// Each entry of an archive, or `None` for what is none.
fn entries(body: &[u8]) -> Option<Result<Vec<Entry>>> {
    let mut archive = ZipArchive::new(Cursor::new(body)).ok()?;
    let count = archive.len();
    let mut entry = |index: usize| -> Result<Entry> {
        let mut entry = archive.by_index(index)?;
        let name = entry.name()?.into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        Ok((name, bytes))
    };
    Some((0..count).map(&mut entry).collect())
}

/// A name in an archive has no dot at its end, so a mark stands there without its own. This puts it back, and a
/// mark is found wherever it is.
fn with_dots(text: &str) -> String {
    let mut whole = String::with_capacity(text.len());
    let mut rest = text;
    let next = |rest: &str| {
        MARKS
            .iter()
            .filter_map(|word| Some((rest.find(word)?, word.len())))
            .min()
    };
    while let Some((at, length)) = next(rest) {
        let number = rest[at + length..].bytes();
        let end = at + length + number.take_while(u8::is_ascii_digit).count();
        whole.push_str(&rest[..end]);
        if !rest[end..].starts_with('.') {
            whole.push('.');
        }
        rest = &rest[end..];
    }
    whole.push_str(rest);
    whole
}

/// Everything that an export says, or `None` for an answer that is none.
pub(super) fn text(body: &[u8]) -> Result<Option<String>> {
    let Some(entries) = entries(body) else {
        return Ok(None);
    };
    let mut text = String::new();
    for (name, bytes) in entries? {
        text.push_str(&name);
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&bytes));
        text.push('\n');
    }
    Ok(Some(with_dots(&text)))
}

/// An export of everything has the pages that its reader can open, all of them and no other.
pub(super) fn has_only(body: &[u8], expected: BTreeSet<Uuid>) -> Result<()> {
    let exported = pages(body)?;
    ensure!(
        exported == expected,
        "the export has {exported:?} and not {expected:?}"
    );
    Ok(())
}

/// An export is everything at once, and is not among what the assistant of the server reads.
pub(super) fn is_refused(status: StatusCode) -> Result<()> {
    ensure!(
        status == StatusCode::FORBIDDEN,
        "the assistant asked for an export and was answered {status}"
    );
    Ok(())
}

/// The pages that are in an export.
fn pages(body: &[u8]) -> Result<BTreeSet<Uuid>> {
    let entries = entries(body).context("it is no archive")??;
    let names = entries
        .iter()
        .filter_map(|(name, _)| name.strip_prefix(PAGES));
    let ids = names.map(|name| Uuid::try_parse(name.trim_end_matches(".json")));
    Ok(ids.collect::<Result<_, _>>()?)
}

#[test]
fn a_mark_without_its_dot_is_a_mark() {
    let text = with_dots("ROOM-1/SECRET-12/SECRET-3.md has TEXT-4. and FILE-70");
    assert_eq!(
        text,
        "ROOM-1./SECRET-12./SECRET-3.md has TEXT-4. and FILE-70."
    );
    let marks = super::known::marks(&text);
    let expected = ["FILE-70.", "ROOM-1.", "SECRET-12.", "SECRET-3.", "TEXT-4."];
    assert_eq!(marks, expected.map(str::to_owned).into());
}
