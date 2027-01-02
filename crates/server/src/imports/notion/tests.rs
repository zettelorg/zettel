//! What becomes of pages of Notion, whatever is in them.

mod order;
mod words;

use anyhow::Result;
use zettel_api::{ImportWarning as W, WarningCount};
use zettel_test_support::notion::{Packed, export, html, markdown};
use zettel_test_support::vault::File;

use super::*;
use crate::imports::testing::{InMemory, read, session};
use crate::imports::whole::{Bounds, Whole, whole};

const PLENTY: usize = 4 << 30;
const ID: &str = "b0000000000000000000000000000001";

fn made(session: &mut InMemory, number: u32) -> Result<Whole> {
    let is_over = &|| false;
    let bounds = Bounds {
        room: PLENTY,
        is_over,
    };
    Ok(whole(session, ItemOrdinal(number), &[], bounds)?)
}

fn of(files: &[File]) -> Result<Vec<u8>> {
    export(files, 1, Packed::Stored)
}

/// The analysis and the run say the same of every page, and no word of one is lost without a word.
#[test]
fn every_page_is_made() -> Result<()> {
    for files in [markdown(), html()] {
        let zip = of(&files)?;
        let mut session = session(zip.clone())?;
        let found = read(zip)?;
        assert_eq!(found.items.len(), usize::try_from(found.report.importable)?);
        for item in &found.items {
            let whole = made(&mut session, item.ordinal.0)?;
            assert!(!whole.is_lost, "{item:?}");
            let mut all = Tally::from_counts(&item.warnings);
            all.add_all(&whole.tally);
            assert_eq!(found.warnings(item), all.counts(), "{item:?}");
        }
    }
    Ok(())
}

#[test]
fn a_page_that_is_damaged_or_too_long_has_its_original() -> Result<()> {
    let long: String = (0..2_500_000).map(|number| format!("w{number} ")).collect();
    let found = read(of(&[(format!("A {ID}.md"), long.into_bytes())])?)?;
    assert!(found.is_hopeless(&found.items[0]));
    let too_large = WarningCount {
        warning: W::PageTooLarge,
        count: 1,
    };
    assert_eq!(found.warnings(&found.items[0]), [too_large]);
    // Letters that are none.
    let found = read(of(&[(format!("A {ID}.md"), b"a \x81\x00 b".to_vec())])?)?;
    assert!(!found.is_hopeless(&found.items[0]));
    Ok(())
}

/// What no cell can hold is on the page of its row, with the name of its column.
#[test]
fn a_long_value_stands_on_its_page() -> Result<()> {
    let long = "word ".repeat(1_000);
    let table = format!("Name,Note\nA,\"{long}\"\n");
    let mut session = session(of(&[(format!("T {ID}.csv"), table.into_bytes())])?)?;
    let row = made(&mut session, 1)?;
    let text = format!("{:?}", row.parts[0].blocks);
    assert!(
        text.contains("Note:") && text.contains("word word"),
        "{text:.200}"
    );
    let counts: Vec<_> = row
        .tally
        .counts()
        .into_iter()
        .map(|it| (it.warning, it.count))
        .collect();
    assert_eq!(counts, [(W::PropertyAsText, 1)]);
    assert!(row.parts[0].extras.properties.values.is_empty());
    Ok(())
}

/// Two rows that cannot be told apart get no value that only one of them has, and the report names its column.
#[test]
fn a_value_of_one_of_two_rows_is_told() -> Result<()> {
    let page = (
        format!("T {ID}/Tea b0000000000000000000000000000002.md"),
        b"# Tea\n\nText".to_vec(),
    );
    let table = (
        format!("T {ID}.csv"),
        b"Name,Note\nTea,mine\nTea,yours\n".to_vec(),
    );
    let mut session = session(of(&[table, page])?)?;
    let database = made(&mut session, 0)?;
    let details: std::collections::HashMap<_, _> = database.tally.details().into_iter().collect();
    let told: Vec<_> = details[&W::PropertiesLeftOut]
        .iter()
        .map(|it| (&*it.text, it.count))
        .collect();
    assert_eq!(told, [("Note", 2)]);
    Ok(())
}

/// A quote that nobody has closed makes one cell of all that follows. It is a file then, and the page fits.
#[test]
fn a_cell_that_fits_in_no_block_is_a_file() -> Result<()> {
    let lines = "line\n".repeat(60_000);
    let long: String = (0..2_500_000).map(|number| format!("{number} ")).collect();
    for cell in [&lines, &long] {
        let table = format!("Name,Note,More\nA,\"{cell}\",\"{}\"\n", "word ".repeat(900));
        let zip = of(&[(format!("T {ID}.csv"), table.into_bytes())])?;
        let mut session = session(zip)?;
        let row = made(&mut session, 1)?;
        assert_eq!(row.parts.len(), 1);
        let [file] = row.parts[0].files.as_slice() else {
            anyhow::bail!("{:?}", row.parts[0].files.len());
        };
        assert_eq!(file.name, "Note.txt");
        assert_eq!(
            file.size_in(session.export.archive()),
            cell.trim().len() as u64
        );
        assert_eq!(row.parts[0].blocks.len(), 2, "the other one is a paragraph");
    }
    Ok(())
}
