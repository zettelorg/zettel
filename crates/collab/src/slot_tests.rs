use std::time::Duration;

use bytes::Bytes;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_doc::engine::{ClientId, Remains, UnseenText};

use super::*;
use crate::batch::{Brings, ClientRow, Origin};
use crate::note::{NoteChange, NoteKey, NoteStep};
use crate::position::Generation;
use crate::update::OriginalUpdate;

fn slot() -> SaveSlot {
    with_batches_of(100)
}

fn with_batches_of(batch_bytes: usize) -> SaveSlot {
    let body = BodyId {
        workspace: WorkspaceId(Uuid::nil()),
        page: PageId(Uuid::nil()),
        generation: Generation::new(1),
    };
    let policy = Policy {
        batch_bytes,
        batch_rows: 5,
        ..Policy::default()
    };
    SaveSlot::new(body, &policy)
}

/// A group of rows with these numbers, of so many bytes each.
fn group(seqs: std::ops::RangeInclusive<u32>, bytes: usize) -> Group {
    let origin = Origin {
        writer: ClientId::new(7).unwrap(),
        peer: None,
    };
    let rows = seqs.clone().map(|seq| Row {
        seq: LogSeq::new(seq),
        update: OriginalUpdate::new(Bytes::from(vec![0; bytes])),
        author: None,
        through: None,
        brings: Brings::New,
        origin,
    });
    Group {
        first: LogSeq::new(*seqs.start()),
        rows: rows.collect(),
        client: None,
        notes: Vec::new(),
        ticket: None,
        receipt: None,
        account: None,
        taken_at: Instant::now(),
    }
}

fn size(rows: usize, bytes: usize) -> Unsaved {
    Unsaved {
        rows,
        bytes: bytes + rows * 400,
    }
}

fn numbers(batch: &Batch) -> Vec<u32> {
    batch.rows().map(|row| row.seq.get()).collect()
}

fn end(slot: &SaveSlot, batch: &Arc<Batch>, result: SaveResult) -> Settled {
    slot.settle(&batch.ended(result))
}

#[test]
fn nothing_is_handed_out_while_a_batch_is_out() {
    let slot = slot();
    assert!(slot.freeze(Instant::now()).is_none());
    slot.push(group(1..=1, 10));
    let first = slot.freeze(Instant::now()).unwrap();
    slot.push(group(2..=2, 10));
    slot.push(group(3..=3, 10));
    assert!(slot.freeze(Instant::now()).is_none());
    assert!(!slot.is_ready());
    let settled = end(&slot, &first, SaveResult::Saved);
    assert!(matches!(settled, Settled::Stored(_)));
    assert_eq!(numbers(&slot.freeze(Instant::now()).unwrap()), [2, 3]);
}

#[test]
fn what_was_not_stored_goes_again_unchanged() {
    for result in [SaveResult::Locked, SaveResult::Failed, SaveResult::Unclear] {
        let slot = slot();
        slot.push(group(1..=2, 10));
        let batch = slot.freeze(Instant::now()).unwrap();
        slot.push(group(3..=3, 10));
        assert!(matches!(end(&slot, &batch, result), Settled::Again));
        assert!(slot.is_ready());
        let again = slot.freeze(Instant::now()).unwrap();
        assert!(Arc::ptr_eq(&batch, &again), "{result:?}");
        assert!(slot.freeze(Instant::now()).is_none());
    }
}

#[test]
fn only_the_batch_that_is_out_can_end() {
    let slot = slot();
    slot.push(group(1..=1, 10));
    let first = slot.freeze(Instant::now()).unwrap();
    assert!(matches!(
        end(&slot, &first, SaveResult::Saved),
        Settled::Stored(_)
    ));
    slot.push(group(2..=2, 10));
    let second = slot.freeze(Instant::now()).unwrap();
    // An answer that comes twice must not confirm what comes after it.
    assert!(matches!(
        end(&slot, &first, SaveResult::Saved),
        Settled::Ignored
    ));
    assert!(!slot.is_empty());
    assert!(matches!(
        end(&slot, &second, SaveResult::Failed),
        Settled::Again
    ));
    // It came back, so this cannot be about the next try.
    assert!(matches!(
        end(&slot, &second, SaveResult::Saved),
        Settled::Ignored
    ));
}

#[test]
fn a_batch_ends_at_its_limits_and_keeps_the_order() {
    let slot = slot();
    for seq in 1..=7 {
        slot.push(group(seq..=seq, 10));
    }
    slot.push(group(8..=8, 95));
    slot.push(group(9..=9, 10));
    let mut batches = Vec::new();
    while let Some(batch) = slot.freeze(Instant::now()) {
        batches.push(numbers(&batch));
        assert!(matches!(
            end(&slot, &batch, SaveResult::Saved),
            Settled::Stored(_)
        ));
    }
    assert_eq!(batches, [vec![1, 2, 3, 4, 5], vec![6, 7], vec![8], vec![9]]);
}

#[test]
fn a_group_is_never_cut() {
    let slot = slot();
    slot.push(group(1..=2, 10));
    slot.push(group(3..=20, 50));
    slot.push(group(21..=21, 10));
    let mut sizes = Vec::new();
    while let Some(batch) = slot.freeze(Instant::now()) {
        sizes.push(numbers(&batch).len());
        assert!(matches!(
            end(&slot, &batch, SaveResult::Saved),
            Settled::Stored(_)
        ));
    }
    assert_eq!(sizes, [2, 18, 1]);
}

#[test]
fn unsaved_bytes_are_counted_until_they_are_stored() {
    let slot = slot();
    slot.push(group(1..=2, 40));
    slot.push(group(3..=3, 40));
    assert_eq!(slot.unsaved(), size(3, 120));
    let batch = slot.freeze(Instant::now()).unwrap();
    assert_eq!(batch.bytes(), 80);
    assert_eq!(slot.unsaved(), size(3, 120));
    assert!(matches!(
        end(&slot, &batch, SaveResult::Unclear),
        Settled::Again
    ));
    assert_eq!(slot.unsaved(), size(3, 120));
    let batch = slot.freeze(Instant::now()).unwrap();
    assert!(matches!(
        end(&slot, &batch, SaveResult::Saved),
        Settled::Stored(_)
    ));
    assert_eq!(slot.unsaved(), size(1, 40));
}

#[test]
fn a_batch_without_rows_knows_its_place() {
    let slot = slot();
    let empty = Group {
        rows: Vec::new(),
        ..group(4..=4, 0)
    };
    slot.push(empty);
    let batch = slot.freeze(Instant::now()).unwrap();
    assert_eq!((batch.first(), batch.rows().count()), (LogSeq::new(4), 0));
}

#[test]
fn after_a_conflict_everything_gets_new_numbers_in_the_same_order() {
    let slot = slot();
    slot.push(group(1..=2, 10));
    let batch = slot.freeze(Instant::now()).unwrap();
    slot.push(group(3..=3, 11));
    assert!(matches!(
        end(&slot, &batch, SaveResult::Conflict),
        Settled::Conflict
    ));
    slot.hold(true);
    assert!(slot.freeze(Instant::now()).is_none());
    assert_eq!(slot.renumber(LogSeq::new(10)), LogSeq::new(13));
    assert_eq!(slot.unsaved(), size(3, 31));
    slot.hold(false);
    let batch = slot.freeze(Instant::now()).unwrap();
    assert_eq!(
        (batch.first(), numbers(&batch)),
        (LogSeq::new(11), vec![11, 12, 13])
    );
}

#[test]
fn the_oldest_edit_counts_whether_it_is_out_or_not() {
    let slot = slot();
    assert_eq!(slot.oldest(), None);
    let old = Instant::now();
    slot.push(Group {
        taken_at: old,
        ..group(1..=1, 10)
    });
    slot.push(Group {
        taken_at: old + Duration::from_secs(1),
        ..group(2..=6, 10)
    });
    assert_eq!(slot.oldest(), Some(old));
    let batch = slot.freeze(Instant::now()).unwrap();
    assert_eq!(slot.oldest(), Some(old));
    assert!(matches!(
        end(&slot, &batch, SaveResult::Saved),
        Settled::Stored(_)
    ));
    assert_eq!(slot.oldest(), Some(old + Duration::from_secs(1)));
}

fn note(clock: u64, text: &str) -> Note {
    let client = ClientId::new(7).unwrap();
    Note {
        key: NoteKey { client, clock },
        text: UnseenText {
            client,
            clocks: std::iter::once(clock..clock + text.len() as u64).collect(),
            text: text.to_owned(),
            element: None,
            block: None,
            after: None,
        },
    }
}

fn new(note: Note) -> NoteStep {
    NoteStep::New(note.key, Remains::new(note.text))
}

fn less(note: &Note, clock: u64) -> NoteStep {
    NoteStep::Less(note.key, std::iter::once(clock..clock + 1).collect())
}

fn with(seq: u32, notes: Vec<NoteStep>) -> Group {
    Group {
        notes,
        ..group(seq..=seq, 10)
    }
}

fn changes(slot: &SaveSlot) -> Vec<NoteChange> {
    let batch = slot.freeze(Instant::now()).unwrap();
    let changes = batch.notes().cloned().collect();
    end(slot, &batch, SaveResult::Saved);
    changes
}

#[test]
fn a_batch_says_once_what_becomes_of_each_note() {
    let slot = with_batches_of(10_000);
    let (made, other) = (note(1, "text"), note(9, "x"));
    slot.push(with(1, vec![new(made.clone()), new(other.clone())]));
    slot.push(with(2, vec![NoteStep::Gone(other.key), less(&made, 4)]));
    let shorter = NoteChange::Keep(note(1, "tex"));
    assert_eq!(changes(&slot), [shorter, NoteChange::Forget(other.key)]);
    // The note is stored, and this batch knows only what was taken out of it since.
    slot.push(with(3, vec![less(&made, 3)]));
    assert_eq!(changes(&slot), [NoteChange::Keep(note(1, "te"))]);
}

/// A batch has the notes as they are after its own groups. What a later group does is not stored yet.
#[test]
fn what_a_later_group_does_to_a_note_is_in_a_later_batch() {
    let slot = slot();
    let made = note(1, "text");
    // The text alone is more than a batch has room for.
    slot.push(with(1, vec![new(made.clone())]));
    slot.push(with(2, vec![NoteStep::Gone(made.key)]));
    assert_eq!(changes(&slot), [NoteChange::Keep(made.clone())]);
    assert_eq!(changes(&slot), [NoteChange::Forget(made.key)]);
}

/// Nobody knows whether the batch that is out is stored, so the database may have the notes as they
/// were before it or after it.
#[test]
fn notes_are_the_same_whether_the_batch_was_stored_or_not() {
    let made = note(1, "text");
    for stored in [vec![], vec![note(1, "tex")]] {
        let slot = with_batches_of(10_000);
        slot.push(with(1, vec![new(made.clone()), less(&made, 4)]));
        let _batch = slot.freeze(Instant::now()).unwrap();
        slot.push(with(2, vec![less(&made, 3)]));
        let notes = slot.reload_notes(&stored).into_notes();
        let notes: Vec<_> = notes.map(|(_, text)| text.text().text).collect();
        assert_eq!(notes, ["te"]);
    }
}

/// The room says nothing of a note that it does not know, or the text would be forgotten.
#[test]
fn nothing_is_said_about_a_note_that_is_not_known() {
    let slot = slot();
    slot.push(with(1, vec![less(&note(1, "text"), 1)]));
    assert_eq!(changes(&slot), []);
}

#[test]
fn a_step_is_small_and_counts_with_the_memory_that_it_takes() {
    let slot = slot();
    let made = note(1, &"a".repeat(1_000_000));
    slot.push(with(1, vec![new(made.clone())]));
    assert!(slot.unsaved().bytes > 1_000_000);
    let batch = slot.freeze(Instant::now()).unwrap();
    end(&slot, &batch, SaveResult::Saved);
    assert_eq!(slot.unsaved(), Unsaved::default());
    // It keeps the text, to write it out when something has gone from it.
    let before = slot.held();
    assert!((1_000_000..1_010_000).contains(&before));
    for seq in 2..102 {
        slot.push(with(seq, vec![less(&made, u64::from(seq) * 2)]));
    }
    assert!(slot.held() < before + 100_000);
    // That is once, however many letters went.
    let _batch = slot.freeze(Instant::now()).unwrap();
    assert!((before + 1_000_000..before + 1_100_000).contains(&slot.held()));
}

#[test]
fn a_batch_that_never_ends_goes_again_and_its_late_end_changes_nothing() {
    let slot = slot();
    let start = Instant::now();
    slot.push(group(1..=1, 10));
    let batch = slot.freeze(start).unwrap();
    assert!(!slot.take_back(start - Duration::from_secs(1)));
    assert!(slot.freeze(start).is_none());
    assert!(slot.take_back(start));
    assert!(matches!(
        end(&slot, &batch, SaveResult::Saved),
        Settled::Ignored
    ));
    let again = slot.freeze(start).unwrap();
    assert!(Arc::ptr_eq(&batch, &again));
    // The first try has ended after all. They are the same rows, so this is as good as the second.
    assert!(matches!(
        end(&slot, &batch, SaveResult::Saved),
        Settled::Stored(_)
    ));
}

#[test]
fn a_group_that_is_left_out_leaves_the_owner_of_its_client_to_the_next() {
    let slot = slot();
    let row = ClientRow {
        client: ClientId::new(7).unwrap(),
        account: UserId(Uuid::nil()),
    };
    slot.push(Group {
        client: Some(row),
        ..group(1..=1, 10)
    });
    slot.push(group(2..=2, 10));
    assert!(slot.remove(LogSeq::new(9)).is_none());
    assert_eq!(slot.remove(LogSeq::new(1)).unwrap().client, None);
    assert_eq!(slot.unsaved(), size(1, 10));
    let batch = slot.freeze(Instant::now()).unwrap();
    assert_eq!(batch.clients().collect::<Vec<_>>(), [row]);
    // What is out stays as it is.
    assert!(slot.remove(LogSeq::new(2)).is_none());
}
