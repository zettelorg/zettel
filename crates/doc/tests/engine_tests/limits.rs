//! Every limit, just below and just above.

use zettel_doc::engine::{
    Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, EditRefusal,
    Element, Fault, Held, Limits, LoadError, NodePath, OctoEngine, Refusal, SnapshotError, Stored,
};

use crate::crafted::{Bytes, conflicts, held, nested};
use crate::documents::{apply, block, client, config, empty, everything, insert, loaded, refusal};

fn limited(change: impl FnOnce(&mut Limits)) -> OctoEngine {
    let mut config = config();
    change(&mut config.limits);
    OctoEngine::create(client(1_000), config).unwrap()
}

fn paragraph(len: usize) -> Element {
    block(&"x".repeat(len))
}

/// An update that puts a block of `len` letters in an empty document.
fn update_of(client: u64, len: usize) -> Vec<u8> {
    insert(&mut empty(client), 0, vec![paragraph(len).into()])
}

#[test]
fn an_update_may_be_as_large_as_the_limit() {
    let update = update_of(1, 100);
    let bytes = update.len();
    assert!(matches!(
        apply(&mut limited(|limits| limits.update_bytes = bytes), &update),
        Applied::Changed { .. }
    ));
    let max = bytes - 1;
    assert_eq!(
        refusal(&mut limited(|limits| limits.update_bytes = max), &update),
        Refusal::UpdateTooLarge { bytes, max }
    );
}

#[test]
fn structs_and_deleted_ranges_are_counted_before_anything_is_built() {
    let mut engine = limited(|limits| limits.update_structs = 5);
    assert!(engine.apply_update(&conflicts(1, 5)).is_ok());
    let expected = Refusal::TooManyStructs { max: 5 };
    assert_eq!(refusal(&mut engine, &conflicts(2, 3)), expected);

    let ranges = |count: u64| {
        let update = Bytes::default().uints([0, 1, 1, count]);
        let ranges = (0..count).fold(update, |update, n| update.uints([2 * n, 1]));
        ranges.0
    };
    assert!(engine.apply_update(&ranges(5)).is_ok());
    assert_eq!(refusal(&mut engine, &ranges(6)), expected);
    // It says there are 2^50 of them, and then nothing.
    let huge = Bytes::default().uints([1, 1 << 50, 1, 0]).0;
    assert!(matches!(refusal(&mut engine, &huge), Refusal::Malformed(_)));
}

/// A page of 6.4 MB has 295,801 structs, and a client that was offline sends all of them.
#[test]
fn the_default_lets_a_million_structs_through() {
    assert!(Limits::default().update_structs >= 1_000_000);
}

#[test]
fn a_document_grows_up_to_its_limit() {
    let max = 5_000;
    let mut engine = limited(|limits| limits.document_bytes = max);
    let mut clients = 1..;
    let refused = loop {
        let update = update_of(clients.next().unwrap(), 100);
        match engine.apply_update(&update) {
            Ok(_) => assert!(everything(&engine).len() <= max),
            Err(ApplyError::Refused(refused)) => break refused,
            Err(ApplyError::Fault(fault)) => panic!("{fault}"),
        }
    };
    assert_eq!(refused, Refusal::DocumentTooLarge { max });
    assert!(everything(&engine).len() > max - 200);

    // The same for the server's own edits, and there is always room to delete.
    let nodes = vec![paragraph(200).into()];
    let edit = Edit::Insert {
        parent: NodePath::ROOT,
        index: 0,
        nodes,
    };
    let refused = engine.edit(&edit).unwrap_err();
    let expected = EditRefusal::DocumentTooLarge { max };
    assert_eq!(refused, EditError::Refused(expected));
    let delete = Edit::Replace {
        parent: NodePath::ROOT,
        range: 0..20,
        nodes: vec![],
    };
    assert!(engine.edit(&delete).unwrap().is_some());
    assert!(engine.edit(&edit).unwrap().is_some());
    engine.encode_snapshot().unwrap();
}

/// Deleting every other letter takes two bytes each and leaves a struct of ten for each.
#[test]
fn a_small_update_cannot_blow_a_document_up() {
    let max = 20_000;
    let mut engine = limited(|limits| limits.document_bytes = max);
    let _ = apply(&mut engine, &update_of(1, 4_000));
    let ranges = (0..1_900).fold(Bytes::default().uints([0, 1, 1, 1_900]), |update, n| {
        update.uints([2 + 2 * n, 1])
    });
    assert!(ranges.0.len() < 10_000);
    let fault = engine.apply_update(&ranges.0).unwrap_err();
    assert_eq!(fault, ApplyError::Fault(Fault::DocumentTooLarge { max }));
    assert_eq!(engine.tree(), Err(Fault::Unusable));
}

#[test]
fn elements_nest_up_to_the_limit() {
    let max = Limits::default().nesting;
    assert_eq!(max, 32);
    let mut engine = empty(1_000);
    let _ = apply(&mut engine, &nested(32));
    engine.tree().unwrap();

    for depth in [33, 1_000, 5_000] {
        let update = nested(depth);
        let fault = empty(1_000).apply_update(&update).unwrap_err();
        assert_eq!(fault, ApplyError::Fault(Fault::NestedTooDeeply { max }));
        let stored = Stored {
            snapshot: Some(&update),
            log: vec![],
        };
        let error = OctoEngine::load(ClientId::random(), &stored, config()).unwrap_err();
        assert_eq!(error, LoadError::Fault(Fault::NestedTooDeeply { max }));
    }

    // The server cannot go deeper either: one more fits at level 31, two do not.
    let at_level_31 = NodePath(vec![0; 31]);
    let edit = |nodes| Edit::Insert {
        parent: at_level_31.clone(),
        index: 0,
        nodes,
    };
    let two = Element::new("a").with_child(Element::new("b"));
    let refused = engine.edit(&edit(vec![two.into()])).unwrap_err();
    let expected = EditRefusal::NestedTooDeeply { max };
    assert_eq!(refused, EditError::Refused(expected));
    assert!(engine.edit(&edit(vec![Element::new("a").into()])).is_ok());
}

#[test]
fn nesting_that_arrives_out_of_order_is_noticed() {
    let update = nested(20);
    let deeper = {
        // Client 2 goes on inside the last element of client 1.
        let mut update = Bytes::default().uints([1, 20, 2, 0]);
        for level in 0..20 {
            let (client, clock) = if level == 0 { (1, 19) } else { (2, level - 1) };
            update = update.item(7).in_item(client, clock).uint(3).text("a");
        }
        update.uint(0).0
    };
    let mut engine = empty(1_000);
    assert!(matches!(apply(&mut engine, &deeper), Applied::Held { .. }));
    let fault = engine.apply_update(&update).unwrap_err();
    assert_eq!(fault, ApplyError::Fault(Fault::NestedTooDeeply { max: 32 }));
}

#[test]
fn only_so_many_updates_may_wait() {
    let mut engine = limited(|limits| limits.held_updates = 3);
    // The first is sent twice, which does not count.
    for client in [11, 11, 12, 13] {
        assert_eq!(
            apply(&mut engine, &held(client)),
            Applied::Held { cleanup: None }
        );
    }
    let bytes = 3 * held(11).len();
    assert_eq!(engine.held(), Held { updates: 3, bytes });
    let expected = Refusal::TooManyHeld { updates: 3, bytes };
    assert_eq!(refusal(&mut engine, &held(14)), expected);
    assert_eq!(engine.encode_snapshot(), Err(SnapshotError::UpdatesHeld(3)));

    // Whatever does not have to wait is still welcome, above all what the others wait for.
    let own = update_of(20, 5);
    assert!(matches!(apply(&mut engine, &own), Applied::Changed { .. }));
    let _ = apply(&mut engine, &conflicts(1, 101));
    assert_eq!(engine.held(), Held::default());
    engine.encode_snapshot().unwrap();
}

#[test]
fn only_so_many_bytes_may_wait() {
    let mut engine = limited(|limits| limits.held_bytes = 50);
    assert_eq!(
        apply(&mut engine, &held(11)),
        Applied::Held { cleanup: None }
    );
    // Changes to a block that has not arrived.
    let mut peer = empty(5);
    insert(&mut peer, 0, vec![block("").into()]);
    let late = insert(&mut peer, 1, vec![paragraph(100).into()]);
    let bytes = held(11).len();
    let expected = Refusal::TooManyHeld { updates: 1, bytes };
    assert_eq!(refusal(&mut engine, &late), expected);
}

#[test]
fn the_updates_that_waited_are_counted_again_after_a_load() {
    let mut peer = empty(5);
    let updates: Vec<_> = (0..4)
        .map(|n| insert(&mut peer, n, vec![block("ab").into()]))
        .collect();
    // The second never arrived, so the third and fourth wait.
    let log = [
        updates[0].clone(),
        updates[2].clone(),
        held(9),
        updates[3].clone(),
        held(9),
    ];
    let mut engine = loaded(None, &log);
    assert_eq!(engine.held_log_entries(), [1, 2, 3, 4]);
    assert_eq!(engine.held().updates, 3);
    let _ = apply(&mut engine, &updates[1]);
    assert_eq!(engine.held_log_entries(), [2, 4]);
    assert_eq!(engine.tree().unwrap().plain_text(), "ab\nab\nab\nab");
}

#[test]
fn limits_for_peers_never_lock_a_stored_page() {
    let update = update_of(1, 1_000);
    let mut config: Config = config();
    config.limits.update_bytes = 10;
    config.limits.update_structs = 1;
    config.limits.document_bytes = 10;
    let stored = Stored {
        snapshot: Some(&update),
        log: vec![],
    };
    let engine = OctoEngine::load(ClientId::random(), &stored, config).unwrap();
    engine.encode_snapshot().unwrap();
}

#[test]
fn damaged_storage_says_which_part() {
    let (update, incomplete) = (update_of(1, 10), held(3));
    let load =
        |snapshot, log| OctoEngine::load(ClientId::random(), &Stored { snapshot, log }, config());
    assert!(matches!(
        load(Some(&update[..9]), vec![]),
        Err(LoadError::Snapshot(_))
    ));
    assert_eq!(
        load(Some(&incomplete), vec![]).unwrap_err(),
        LoadError::SnapshotIncomplete
    );
    assert!(matches!(
        load(Some(&update), vec![&update, &update[..9]]),
        Err(LoadError::LogEntry { index: 1, .. })
    ));
}

#[test]
fn a_state_vector_is_checked() {
    let engine = empty(1);
    for bytes in [&[][..], &[1], &[0, 0], &[0xff; 20]] {
        assert!(
            matches!(engine.diff(bytes), Err(DiffError::StateVector(_))),
            "{bytes:?}"
        );
    }
}
