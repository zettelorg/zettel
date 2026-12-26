//! Every limit, just below and just above.

use std::time::{Duration, Instant};

use zettel_doc::engine::{
    Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, EditRefusal,
    Element, Fault, Limits, LoadError, MAX_SAFE_INTEGER, Message, MessageLimits, NodePath,
    OctoEngine, Refusal, Stored,
};

use crate::crafted::{Bytes, ELEMENT, HAS_LEFT, STRING, TEXT, TYPE, conflicts, nested, too_early};
use crate::documents::{
    apply, block, client, config, empty, everything, insert, is_unchanged, loaded, refusal, writer,
};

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
    assert!(engine.apply_update(&conflicts(5), client(1)).is_ok());
    let expected = Refusal::TooManyStructs { max: 5 };
    assert_eq!(refusal(&mut engine, &conflicts(6)), expected);

    let ranges = |count: u64| {
        let update = Bytes::default().uints([0, 1, 1, count]);
        let ranges = (0..count).fold(update, |update, n| update.uints([n, 1]));
        ranges.0
    };
    assert!(engine.apply_update(&ranges(5), client(1)).is_ok());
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
        match engine.apply_update(&update, writer(&update)) {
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
    let refused = engine.edit(engine.revision(), &edit).unwrap_err();
    let expected = EditRefusal::DocumentTooLarge { max };
    assert_eq!(refused, EditError::Refused(expected));
    let delete = Edit::Replace {
        parent: NodePath::ROOT,
        range: 0..20,
        nodes: vec![],
    };
    assert!(engine.edit(engine.revision(), &delete).unwrap().is_some());
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    engine.encode_snapshot().unwrap();
}

/// A browser sends again what it does not know to be stored, and a page is loaded from its log and what
/// is not saved yet, in which the same update can be twice.
#[test]
fn what_a_full_document_has_already_needs_no_room() {
    let max = 5_000;
    let mut engine = limited(|limits| limits.document_bytes = max);
    let text = |letters: usize| {
        let update = Bytes::default().uints([1, 2, 5, 0]);
        let update = update.item(TYPE).in_root().uint(TEXT);
        let update = update.item(STRING).in_item(5, 0);
        update.text(&"a".repeat(letters)).uint(0).0
    };
    let first = text(4_900);
    assert!(!is_unchanged(&apply(&mut engine, &first)));
    assert!(is_unchanged(&apply(&mut engine, &first)));
    // Only what is new in it counts.
    assert!(!is_unchanged(&apply(&mut engine, &text(4_920))));
    let refused = refusal(&mut engine, &text(5_100));
    assert_eq!(refused, Refusal::DocumentTooLarge { max });
}

/// What somebody adds in the browser, with everything that they delete in the same step.
fn step(author: &mut OctoEngine, range: std::ops::Range<usize>, new: usize) -> Vec<u8> {
    let nodes = (0..new).map(|_| paragraph(1).into()).collect();
    let parent = NodePath::ROOT;
    let edit = Edit::Replace {
        parent,
        range,
        nodes,
    };
    let made = author.edit(author.revision(), &edit).unwrap();
    made.expect("it changes something")
}

#[test]
fn a_document_has_a_limit_of_blocks_and_everybody_can_go_on_in_a_full_one() {
    let max = 5;
    let mut engine = limited(|limits| limits.document_children = max);
    let mut author = empty(1);
    let first = step(&mut author, 0..0, max);
    let _ = apply(&mut engine, &first);
    let refused = Refusal::TooManyBlocks { max };
    let before = everything(&engine);
    let mut other = loaded(None, std::slice::from_ref(&first));
    let more = step(&mut other, 2..2, 1);
    assert_eq!(refusal(&mut engine, &more), refused);
    // One goes and two come, also if that is one that has just come.
    let more = step(&mut loaded(None, std::slice::from_ref(&first)), 2..3, 2);
    assert_eq!(refusal(&mut engine, &more), refused);
    assert_eq!(everything(&engine), before);

    // Another kind of block is a new one in the place of the old one, and many can become one.
    let _ = apply(&mut engine, &step(&mut author, 1..2, 1));
    let _ = apply(&mut engine, &step(&mut author, 0..3, 1));
    let _ = apply(&mut engine, &step(&mut author, 3..3, 2));
    assert_eq!(engine.tree().unwrap().children.len(), max);
    assert_eq!(refusal(&mut engine, &step(&mut author, 0..0, 1)), refused);
}

/// From before there was a limit, or because the server has put text back.
#[test]
fn a_document_with_too_many_blocks_can_be_read_and_made_smaller() {
    let mut author = empty(1);
    let first = step(&mut author, 0..0, 10);
    let mut config = config();
    config.limits.document_children = 5;
    let stored = Stored {
        snapshot: None,
        log: vec![&first],
    };
    let mut engine = OctoEngine::load(client(1_000), &stored, config).unwrap();
    assert_eq!(engine.tree().unwrap().children.len(), 10);
    let _ = apply(&mut engine, &step(&mut author, 9..10, 1));
    let _ = apply(&mut engine, &step(&mut author, 0..3, 1));
    assert_eq!(engine.tree().unwrap().children.len(), 8);
    // What died before does not count again.
    let mut late = loaded(None, std::slice::from_ref(&first));
    let twice = step(&mut late, 0..3, 2);
    let refused = Refusal::TooManyBlocks { max: 5 };
    assert_eq!(refusal(&mut engine, &twice), refused);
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
    let fault = engine.apply_update(&ranges.0, client(2)).unwrap_err();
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
        let expected = Refusal::NestedTooDeeply { max };
        assert_eq!(refusal(&mut empty(1_000), &update), expected);
        let stored = Stored {
            snapshot: Some(&update),
            log: vec![],
        };
        let error = OctoEngine::load(ClientId::random(), &stored, config()).unwrap_err();
        assert_eq!(error, LoadError::Fault(Fault::NestedTooDeeply { max }));
    }

    // One more element, by somebody else, inside the last one that is allowed.
    let deeper = Bytes::default().uints([1, 1, 2, 0]).item(7);
    let deeper = deeper.in_item(1, 31).uint(3).text("a").uint(0).0;
    let expected = Refusal::NestedTooDeeply { max };
    assert_eq!(refusal(&mut engine, &deeper), expected);

    // The server cannot go deeper either: one more fits at level 31, two do not.
    let at_level_31 = NodePath(vec![0; 31]);
    let edit = |nodes| Edit::Insert {
        parent: at_level_31.clone(),
        index: 0,
        nodes,
    };
    let two = Element::new("a").with_child(Element::new("b"));
    let refused = engine
        .edit(engine.revision(), &edit(vec![two.into()]))
        .unwrap_err();
    let expected = EditRefusal::NestedTooDeeply { max };
    assert_eq!(refused, EditError::Refused(expected));
    let one = edit(vec![Element::new("a").into()]);
    assert!(engine.edit(engine.revision(), &one).is_ok());
}

/// Adding a block to a large document must not mean walking all of it. The document has 40,000
/// blocks, and a debug build takes 60 ms to walk them.
#[test]
fn only_new_elements_are_checked_for_their_depth() {
    let mut engine = limited(|limits| limits.document_children = usize::MAX);
    let _ = apply(&mut engine, &conflicts(40_000));
    let update = |client| {
        let update = Bytes::default()
            .uints([1, 1, client, 0])
            .item(HAS_LEFT | TYPE);
        update.uints([1, client, ELEMENT]).text("a").uint(0).0
    };
    let _ = apply(&mut engine, &update(2));
    let quickest = (3..13).map(|client| {
        let update = update(client);
        let start = Instant::now();
        let _ = apply(&mut engine, &update);
        start.elapsed()
    });
    let quickest = quickest.min().unwrap();
    assert!(quickest < Duration::from_millis(5), "{quickest:?}");
}

/// Two elements that are each beside the other, by one client and by two. Nothing that can arrive
/// will ever make sense of them.
#[test]
fn elements_in_a_circle_are_refused() {
    let beside = |update: Bytes, client, clock| {
        let update = update.item(HAS_LEFT | TYPE).uints([client, clock, ELEMENT]);
        update.text("a")
    };
    let one = Bytes::default().uints([1, 2, 7, 0]);
    let one = beside(beside(one, 7, 1), 7, 0).uint(0).0;
    assert_eq!(refusal(&mut empty(1_000), &one), Refusal::WouldWait);

    // By two clients, one after the other.
    let of = |client, other| beside(Bytes::default().uints([1, 1, client, 0]), other, 0);
    let mut engine = empty(1_000);
    for update in [of(8, 9), of(9, 8), of(8, 9)] {
        assert_eq!(refusal(&mut engine, &update.uint(0).0), Refusal::WouldWait);
    }
    assert_eq!(engine.clients(), 0);
}

/// A document in which each of `count` clients from `first` on has written up to this clock.
fn many_clients(first: u64, count: u64, clock: u64) -> Vec<u8> {
    let update = Bytes::default().uint(count);
    let clients = (first..first + count).fold(update, |update, client| {
        update.uints([1, client, 0]).item(0).uint(clock)
    });
    clients.uint(0).0
}

/// With as many clients as are allowed, and the largest numbers there are, the document can be
/// stored and loaded, and everybody can join with its state vector.
#[test]
fn a_document_may_have_only_so_many_clients() {
    let max = Limits::default().clients;
    let first = MAX_SAFE_INTEGER - u64::try_from(max + 10).unwrap();
    let load = |clients| {
        let clients = u64::try_from(clients).unwrap();
        let page = many_clients(first, clients, MAX_SAFE_INTEGER);
        loaded(Some(&page), &[])
    };
    let mut engine = load(max - 1);
    assert_eq!(engine.clients(), max - 1);
    let _ = apply(&mut engine, &update_of(1, 1));
    assert_eq!(engine.clients(), max);
    engine.encode_snapshot().unwrap();

    let state_vector = engine.state_vector().unwrap();
    assert!(state_vector.len() < 1 << 20);
    let join = Message::Other {
        kind: 0x66,
        body: &state_vector,
    };
    let frame = join.encode();
    assert_eq!(Message::decode(&frame, &MessageLimits::default()), Ok(join));

    // Another one is one too many, and so is the server. Those who are in go on.
    let refused = Refusal::TooManyClients { max };
    assert_eq!(refusal(&mut engine, &update_of(2, 1)), refused);
    let nodes = vec![block("a").into()];
    let refused = engine.edit(engine.revision(), &Edit::ReplaceAll { nodes });
    let expected = EditRefusal::TooManyClients { max };
    assert_eq!(refused, Err(EditError::Refused(expected)));
    let clock = Bytes::default().uints([1, 1, 1, 3]).raw(&[0, 1]).uint(0).0;
    let _ = apply(&mut engine, &clock);

    // Loading a page with more of them is always possible.
    let engine = load(max + 10);
    assert_eq!(engine.clients(), max + 10);
    engine.encode_snapshot().unwrap();
}

/// The room refuses what would wait, so a log in which something does is damaged.
#[test]
fn a_log_in_which_something_waits_is_damaged() {
    let mut peer = empty(5);
    let updates: Vec<_> = (0..3)
        .map(|n| insert(&mut peer, n, vec![block("ab").into()]))
        .collect();
    let load = |log: Vec<&[u8]>| {
        let snapshot = None;
        OctoEngine::load(ClientId::random(), &Stored { snapshot, log }, config())
    };
    let error = load(vec![&updates[0], &updates[2], &updates[1]]).unwrap_err();
    assert!(matches!(error, LoadError::LogEntry { index: 1, .. }));
}

/// The empty update stands for an entry of the log that has nothing in it any more.
#[test]
fn an_empty_update_changes_nothing() {
    let update = update_of(1, 10);
    let nothing = vec![0, 0];
    let alone = loaded(None, std::slice::from_ref(&update));
    let mut engine = loaded(None, &[nothing.clone(), update, nothing.clone()]);
    assert_eq!(engine.tree().unwrap(), alone.tree().unwrap());
    assert!(is_unchanged(&apply(&mut engine, &nothing)));
    assert_eq!(loaded(Some(&nothing), &[]).tree(), empty(1).tree());
}

/// The work for one update is limited by the structs one may have, and that for a stored page by
/// the structs that one may have.
#[test]
fn the_work_for_an_update_is_limited_but_not_that_for_a_page() {
    let page = conflicts(200);
    let stored = Stored {
        snapshot: Some(&page),
        log: vec![],
    };
    // It is at the same place as the 200, so it is compared with all of them.
    let last = Bytes::default().uints([1, 1, 2, 0]).item(TYPE).in_root();
    let last = last.uint(ELEMENT).text("a").uint(0).0;
    for (structs, is_allowed) in [(1, false), (100, true)] {
        let mut config = config();
        config.limits.update_structs = structs;
        let mut engine = OctoEngine::load(client(1_000), &stored, config).unwrap();
        let applied = engine.apply_update(&last, client(2));
        assert_eq!(applied.is_ok(), is_allowed, "{structs}");
    }
    let mut config = config();
    config.limits.stored_structs = 1;
    let error = OctoEngine::load(client(1_000), &stored, config).unwrap_err();
    assert!(matches!(error, LoadError::Snapshot(_)));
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
    let (update, incomplete) = (update_of(1, 10), too_early(3));
    let load =
        |snapshot, log| OctoEngine::load(ClientId::random(), &Stored { snapshot, log }, config());
    assert!(matches!(
        load(Some(&update[..9]), vec![]),
        Err(LoadError::Snapshot(_))
    ));
    assert!(matches!(
        load(Some(&incomplete), vec![]),
        Err(LoadError::Snapshot(_))
    ));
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
