//! How much of an export is read in one turn, and with how much memory.

use anyhow::Result;
use zettel_api::ItemOrdinal;
use zettel_test_support::trilium::{TriliumNote, export};

use super::super::testing::{InMemory, session};
use super::*;

const MIB: usize = 1 << 20;

fn unread(count: usize) -> Vec<UnreadNote> {
    let notes = (0..count).map(|number| UnreadNote {
        ordinal: ItemOrdinal(u32::try_from(number).unwrap()),
        warnings: Vec::new(),
    });
    notes.collect()
}

fn of_length(bytes: usize, count: usize) -> Result<InMemory> {
    let html = "word ".repeat(bytes / 5);
    let notes =
        (0..count).map(|number| TriliumNote::text(&format!("note{number:08}"), "Note", &html));
    session(export(&notes.collect::<Vec<_>>())?)
}

fn bounds(room: usize) -> Bounds<'static> {
    Bounds {
        room,
        is_over: &|| false,
    }
}

/// The work on a text is in proportion to its length, so nobody has a long turn by many notes, or by long ones.
#[test]
fn a_turn_is_so_many_bytes_or_one_note() -> Result<()> {
    let all = bounds(512 * MIB);
    for (length, turns) in [(300_000, [3, 3, 1]), (700_000, [1, 1, 1])] {
        let mut session = of_length(length, 7)?;
        let notes = unread(7);
        let mut rest = &notes[..];
        for expected in turns {
            let read = read_some(&mut session, rest, all)?;
            assert_eq!(read.len(), expected, "{length}");
            rest = &rest[read.len()..];
        }
    }
    Ok(())
}

/// What does not fit beside others is asked for again with all the memory, and only what never fits is a file.
#[test]
fn a_note_that_takes_much_memory_waits_for_a_turn_of_its_own() -> Result<()> {
    let short = TriliumNote::text("short0000000", "Short", "<p>x</p>");
    let long = TriliumNote::text("long00000000", "Long", &"<p>x</p>".repeat(12_000));
    let mut session = session(export(&[short, long])?)?;
    let small = bounds(8 * MIB);
    (session.room, session.is_all) = (8 * MIB, false);
    let notes = unread(2);
    assert_eq!(read_some(&mut session, &notes, small)?.len(), 1);
    let refused = read_some(&mut session, &notes[1..], small);
    assert!(matches!(refused, Err(NoPages::NoRoom)), "{refused:?}");
    let read = read_some(&mut session, &notes[1..], bounds(256 * MIB))?;
    assert!(!read[0].is_hopeless);
    session.is_all = true;
    let read = read_some(&mut session, &notes[1..], small)?;
    assert!(read[0].is_hopeless);
    let too_large = read[0].warnings.iter();
    let too_large = too_large.filter(|it| it.warning == ImportWarning::PageTooLarge);
    assert_eq!((too_large.count(), read[0].files.len()), (1, 1));
    Ok(())
}
