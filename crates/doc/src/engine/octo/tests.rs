use super::OctoEngine;
use crate::engine::ranges::union;
use crate::engine::update::scan;
use crate::engine::{Applied, ClientId, Config, DocEngine, Edit, Element, NodePath, Stored};

fn edit(engine: &mut OctoEngine, delete: std::ops::Range<usize>, add: usize) -> Vec<u8> {
    let edit = Edit::Replace {
        parent: NodePath::ROOT,
        range: delete,
        nodes: vec![Element::new("line").into(); add],
    };
    engine.edit(engine.revision(), &edit).unwrap().unwrap()
}

/// A page on which some lines were added and others deleted, and a room that has just loaded it.
fn page_and_room(add: usize, delete: std::ops::Range<usize>) -> (OctoEngine, OctoEngine, ClientId) {
    let config = || Config::new(["line"]);
    let peer = ClientId::random();
    let mut page = OctoEngine::create(peer, config()).unwrap();
    edit(&mut page, 0..0, add);
    edit(&mut page, delete, 0);
    let snapshot = page.encode_snapshot().unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let room = OctoEngine::load(ClientId::random(), &stored, config()).unwrap();
    (page, room, peer)
}

/// Finding the places takes as long as loading the page, so nobody should wait for it who adds a
/// block in the usual way.
#[test]
fn the_places_are_only_found_next_to_what_is_long_gone() {
    // Between two lines that are there, between one and what has come since, next to a line that
    // went a moment ago, and at both ends, where one has long been gone.
    let (mut page, mut room, peer) = page_and_room(6, 0..1);
    for (delete, add) in [
        (1..1, 1),
        (2..2, 1),
        (1..2, 0),
        (1..1, 1),
        (0..0, 1),
        (7..7, 1),
    ] {
        let update = edit(&mut page, delete, add);
        let _ = room.apply_update(&update, peer).unwrap();
        assert!(room.places.is_none());
    }
    assert_eq!(room.tree().unwrap().children, page.tree().unwrap().children);

    // Next to nothing but one that is long gone.
    let (mut page, mut room, peer) = page_and_room(1, 0..1);
    let update = edit(&mut page, 0..0, 1);
    let _ = room.apply_update(&update, peer).unwrap();
    assert!(room.places.is_some());
    assert_eq!(room.tree().unwrap().children, page.tree().unwrap().children);
}

/// Looking for what dies goes through the blocks of the page. Whoever names the same again must not
/// make the engine do that each time, whether the update was the first to bring it or not.
#[test]
fn what_is_deleted_by_name_is_looked_for_once() {
    let (_, mut room, peer) = page_and_room(3, 0..1);
    // An element that is deleted in the update that brings it.
    let element = [
        7, 1, 7, b'd', b'e', b'f', b'a', b'u', b'l', b't', 3, 1, b'a',
    ];
    let brings = [&[1, 1, 9, 0][..], &element, &[1, 9, 1, 0, 1]].concat();
    let writer = ClientId::new(9).unwrap();
    let applied = room.apply_update(&brings, writer).unwrap();
    assert!(matches!(applied, Applied::Changed { .. }));
    let names_it = [0, 1, 9, 1, 0, 1];
    let named = scan(&names_it, 10).unwrap().deletions();
    assert!(room.graves.named_first(&named).is_empty());

    // Everything that was there before.
    let count = room.clocks.of(peer.get());
    let everything = union([(peer.get(), 0..count)]);
    room.bury(&everything).unwrap();
    assert!(room.graves.named_first(&everything).is_empty());
}
