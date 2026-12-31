//! What becomes of notes, whatever is in them.

use anyhow::{Context as _, Result};
use zettel_api::{ImportWarning as W, WarningCount};
use zettel_doc::blocks::weigh;
use zettel_test_support::vault::{File, pack, vault};

use super::*;
use crate::imports::testing::{InMemory, read, session};
use crate::imports::whole::{Bounds, Whole, whole};

const PLENTY: usize = 4 << 30;

fn note(path: &str, text: impl Into<Vec<u8>>) -> File {
    (path.to_owned(), text.into())
}

fn bounds(room: usize) -> Bounds<'static> {
    let is_over = &|| false;
    Bounds { room, is_over }
}

fn made(session: &mut InMemory, number: u32) -> Result<Whole> {
    Ok(whole(session, ItemOrdinal(number), &[], bounds(PLENTY))?)
}

fn counts(whole: &Whole) -> Vec<(W, u32)> {
    let counts = whole.tally.counts().into_iter();
    counts
        .map(|WarningCount { warning, count }| (warning, count))
        .collect()
}

/// The analysis and the run say the same of every note, and a note that is made twice is the same.
#[test]
fn every_note_of_a_vault_has_a_page() -> Result<()> {
    let zip = pack(&vault())?;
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
    Ok(())
}

/// A note that cannot be read has its file on its page, and one that is too long as well.
#[test]
fn a_note_that_cannot_be_read_has_its_original() -> Result<()> {
    let mut zip = pack(&[
        note("a.md", "Something that is said here once"),
        note("b.md", "x"),
    ])?;
    let packed = zip
        .windows(4)
        .position(|it| it == b"a.md")
        .context("no name")?
        + 4;
    zip[packed + 2] ^= 0xff;
    let mut damaged = session(zip)?;
    let whole = made(&mut damaged, 0)?;
    assert!(whole.is_lost);
    assert_eq!(counts(&whole), [(W::DamagedContent, 1)]);
    let names: Vec<_> = whole.parts[0]
        .files
        .iter()
        .map(|file| &*file.name)
        .collect();
    assert_eq!(names, ["a.md"]);

    let long: String = (0..2_500_000).map(|number| format!("w{number} ")).collect();
    let found = read(pack(&[note("a.md", long)])?)?;
    assert!(found.is_hopeless(&found.items[0]));
    let told = found.warnings(&found.items[0]);
    assert_eq!(
        told,
        [WarningCount {
            warning: W::PageTooLarge,
            count: 1
        }]
    );
    Ok(())
}

/// What an import asks for is what it takes: nobody else would know of the rest.
#[test]
fn a_note_takes_no_more_memory_than_it_may() -> Result<()> {
    let embedded = format!(
        "![](data:image/png;base64,{})",
        "iVBORw0KGgoA".repeat(40_000)
    );
    for text in [
        "word **bold** [[a]]\n\n".repeat(4_000),
        "| a | b |\n|---|---|\n".to_owned() + &"| [[a|x]] | 2 |\n".repeat(3_000),
        "- [/] a\n".repeat(8_000),
        "==a== ".repeat(10_000),
        "> ".repeat(2_000) + "x",
        "%%a%% `b` ".repeat(8_000),
        embedded,
        format!("---\n{}---\nx", "key: value\n".repeat(400)),
        "[x][a]\n\n".repeat(3_000) + "[a]: https://example.org/" + &"y".repeat(1_500),
    ] {
        let start: String = text.chars().take(40).collect();
        let mut session = session(pack(&[note("a.md", text), note(".obsidian/x", "")])?)?;
        let mut room = 1 << 20;
        loop {
            (session.room, session.is_all) = (room, false);
            let mut made = None;
            let taken = allocation_counter::measure(|| {
                made = Some(whole(&mut session, ItemOrdinal(0), &[], bounds(room)));
            });
            let taken = usize::try_from(taken.bytes_max)?;
            assert!(taken <= room, "{start}: {taken} of {room}");
            match made.context("it was not called")? {
                Ok(_made) => break,
                Err(NoPages::NoRoom) => room *= 2,
                Err(error) => return Err(error.into()),
            }
        }
        assert!(room <= 512 << 20, "{start}: {room}");
    }
    Ok(())
}

/// Nothing gets lost in a note of any kind: each word is on its page, in its text or in the table at its top.
#[test]
fn every_word_is_on_the_page() -> Result<()> {
    let text = "---\ntitle: T\nk1: w1\nk2: [w2, \"[[w3]]\"]\n---\n# w4\n\nw5 [w6](w7.md) ![w8](w9.png) [[w10|w11]] ![[w12]]\n\n> [!w13]- w14\n> w15\n\n- [w] w16\n\n[^w17]: w18\n\n<w19>w20</w19>\n\n$w21$ `w22`\n\n```w23\nw24\n```\n\n| w25 |\n|---|\n| w26 | w27 |\n";
    let mut session = session(pack(&[note("a.md", text), note(".obsidian/x", "")])?)?;
    let whole = made(&mut session, 0)?;
    let page = serde_json::to_string(&whole.parts[0].blocks)?.to_lowercase();
    for word in (1..=27).map(|number| format!("w{number}")) {
        assert!(page.contains(&word), "{word} is lost: {page}");
    }
    assert!(weigh(&whole.parts[0].blocks) > 0);
    Ok(())
}
