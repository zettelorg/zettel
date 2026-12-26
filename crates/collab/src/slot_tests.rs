use std::time::Duration;

use bytes::Bytes;
use uuid::Uuid;

use super::*;

fn slot() -> SaveSlot {
    let body = BodyId {
        workspace: WorkspaceId(Uuid::nil()),
        page: PageId(Uuid::nil()),
        generation: Generation::new(1),
    };
    let policy = Policy {
        batch_bytes: 100,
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
        origin,
    });
    Group {
        first: LogSeq::new(*seqs.start()),
        rows: rows.collect(),
        client: None,
        notes: Vec::new(),
        ticket: None,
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

#[test]
fn a_batch_says_once_what_becomes_of_each_note() {
    let slot = slot();
    let note = |clock, text: &str| Note {
        key: NoteKey {
            client: ClientId::new(7).unwrap(),
            clock,
        },
        text: UnseenText {
            client: ClientId::new(7).unwrap(),
            clocks: std::iter::once(clock..clock + 4).collect(),
            text: text.to_owned(),
            element: None,
            block: None,
            after: None,
        },
    };
    let with = |seq, notes| Group {
        notes,
        ..group(seq..=seq, 10)
    };
    let (made, shorter, other) = (note(1, "text"), note(1, "te"), note(5, "x"));
    let forgotten = NoteChange::Forget(other.key);
    slot.push(with(
        1,
        vec![NoteChange::Keep(made), NoteChange::Keep(other)],
    ));
    slot.push(with(
        2,
        vec![forgotten.clone(), NoteChange::Keep(shorter.clone())],
    ));
    let batch = slot.freeze(Instant::now()).unwrap();
    let changes: Vec<_> = batch.notes().cloned().collect();
    assert_eq!(changes, [NoteChange::Keep(shorter), forgotten]);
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
