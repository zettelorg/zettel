use super::{Known, MISPLACED, News, Stop, check};
use crate::engine::clocks::Clocks;
use crate::engine::error::Refusal;
use crate::engine::nodes::{Nodes, Parent};
use crate::engine::places::Places;
use crate::engine::update::{Id, scan};

/// Whether an update fits a document that has these clocks.
fn fits(bytes: &[u8], known: &[(u64, u64)]) -> bool {
    let mut clocks = Clocks::default();
    for (client, clock) in known {
        clocks.raise(*client, *clock);
    }
    let known = Known {
        clocks: &clocks,
        loaded: &clocks,
        nodes: &Nodes::default(),
        places: None,
        nesting: 32,
    };
    match check(&scan(bytes, 1_000).unwrap(), known) {
        Ok(_) => true,
        Err(stop) => {
            assert_eq!(stop, Refusal::WouldWait.into());
            false
        }
    }
}

#[test]
fn an_update_goes_on_where_its_client_was() {
    // Two clocks of client 1 from clock 5, after clock 4.
    let bytes = [1, 1, 1, 5, 0x81, 1, 4, 2, 0];
    assert!(!fits(&bytes, &[]));
    assert!(!fits(&bytes, &[(1, 4)]));
    assert!(fits(&bytes, &[(1, 5)]));
    assert!(fits(&bytes, &[(1, 6)]), "one of them is known");
    assert!(fits(&bytes, &[(1, 9)]), "both are");
}

#[test]
fn what_an_update_refers_to_is_there() {
    // Client 1 writes after clock 3 of client 2, and then after its own first.
    let bytes = [1, 2, 1, 0, 0x81, 2, 3, 1, 0x81, 1, 0, 1, 0];
    assert!(!fits(&bytes, &[(2, 3)]));
    assert!(fits(&bytes, &[(2, 4)]));
    // Before something, or in something.
    assert!(!fits(&[1, 1, 1, 0, 0x41, 2, 3, 1, 0], &[(2, 3)]));
    assert!(!fits(&[1, 1, 1, 0, 0x01, 0, 2, 3, 1, 0], &[(2, 3)]));
}

#[test]
fn what_an_update_deletes_and_leaves_out_is_there() {
    let deletes = [0, 1, 1, 1, 3, 2];
    assert!(!fits(&deletes, &[(1, 4)]));
    assert!(fits(&deletes, &[(1, 5)]));
    // It may delete what it writes.
    assert!(fits(&[1, 1, 1, 0, 0, 5, 1, 1, 1, 3, 2], &[]));

    // One clock, four left out, one more.
    let gap = [1, 3, 1, 0, 0, 1, 10, 4, 0, 1, 0];
    assert!(!fits(&gap, &[]));
    assert!(!fits(&gap, &[(1, 4)]));
    assert!(fits(&gap, &[(1, 5)]));
}

#[test]
fn a_circle_would_wait_for_ever() {
    let itself = [1, 1, 1, 0, 0x81, 1, 0, 1, 0];
    assert!(!fits(&itself, &[]));
    let each_other = [2, 1, 2, 0, 0x81, 1, 0, 1, 1, 1, 0, 0x81, 2, 0, 1, 0];
    assert!(!fits(&each_other, &[]));
}

const ROOT: &[u8] = b"\x07default";

/// Client 1: an element in the root, one in that, and one beside the second.
fn three_elements() -> Vec<u8> {
    [
        &[1, 3, 1, 0][..],
        &[7, 1],
        ROOT,
        &[3, 1, b'a'],
        &[7, 0, 1, 0, 3, 1, b'b'],
        &[0x87, 1, 1, 3, 1, b'c'],
        &[0],
    ]
    .concat()
}

fn id(client: u64, clock: u64) -> Id {
    Id { client, clock }
}

fn inside(client: u64, clock: u64) -> Option<Parent> {
    Some(Parent::Item(id(client, clock)))
}

fn position(places: &Places, id: Id) -> Option<Parent> {
    places.find(id).map(|found| found.parent)
}

/// Checks an update for a document that has only what `before` tells.
fn after(
    before: &News,
    places: Option<&Places>,
    nesting: usize,
    bytes: &[u8],
) -> Result<News, Stop> {
    let known = Known {
        clocks: &before.clocks,
        loaded: &before.clocks,
        nodes: &before.nodes,
        places,
        nesting,
    };
    check(&scan(bytes, 100).unwrap(), known)
}

#[test]
fn elements_are_counted_from_the_top() {
    let first = after(&News::default(), None, 2, &three_elements()).unwrap();
    let parent = |news: &News, id| news.nodes.get(id).map(|node| node.parent);
    let found = [0, 1, 2].map(|clock| parent(&first, id(1, clock)));
    assert_eq!(found, [Some(Parent::Document), inside(1, 0), inside(1, 0)]);
    let refused = after(&News::default(), None, 1, &three_elements()).unwrap_err();
    assert_eq!(refused, Refusal::NestedTooDeeply { max: 1 }.into());

    // Client 2 goes on in the last one.
    let second = [1, 1, 2, 0, 7, 0, 1, 2, 3, 1, b'd', 0];
    let deeper = after(&first, None, 3, &second).unwrap();
    assert_eq!(parent(&deeper, id(2, 0)), inside(1, 2));
    let refused = after(&first, None, 2, &second).unwrap_err();
    assert_eq!(refused, Refusal::NestedTooDeeply { max: 2 }.into());
}

#[test]
fn the_index_is_needed_next_to_what_is_not_a_node() {
    let mut before = after(&News::default(), None, 32, &three_elements()).unwrap();
    // Client 1 had written one more thing, which the nodes do not tell of.
    before.clocks.raise(1, 4);
    let beside = |client, clock| [1, 1, 2, 0, 0x87, client, clock, 3, 1, b'd', 0];
    assert!(after(&before, None, 32, &beside(1, 2)).is_ok());
    let stopped = after(&before, None, 32, &beside(1, 3)).unwrap_err();
    assert_eq!(stopped, Stop::NeedsPlaces);

    // With the index it is known. What has come since and is no node is a letter or the like.
    let document = [
        &[1, 4][..],
        &three_elements()[2..three_elements().len() - 1],
        &[0x81, 1, 2, 1, 0],
    ]
    .concat();
    let places = Places::of_document(&scan(&document, 100).unwrap());
    let news = after(&before, Some(&places), 32, &beside(1, 3)).unwrap();
    let parent = news.nodes.get(id(2, 0)).map(|node| node.parent);
    assert_eq!(parent, inside(1, 0));
    let loaded = before.clocks.clone();
    before.clocks.raise(1, 5);
    let known = Known {
        clocks: &before.clocks,
        loaded: &loaded,
        nodes: &before.nodes,
        places: None,
        nesting: 32,
    };
    let stopped = check(&scan(&beside(1, 4), 100).unwrap(), known).unwrap_err();
    assert_eq!(stopped, MISPLACED.into());
}

#[test]
fn everything_is_where_it_belongs() {
    let one = after(&News::default(), None, 32, &three_elements()).unwrap();
    let check = |structs: &[u8]| {
        let bytes = [&[1, 2, 2, 0], structs, &[0]].concat();
        let places = Places::default();
        after(&one, Some(&places), 32, &bytes).map(drop)
    };
    let text = [7, 0, 1, 1, 6];
    let in_text = |step: &[u8]| check(&[&text, step].concat());
    // Letters and marks in a text.
    assert_eq!(in_text(&[4, 0, 2, 0, 1, b'x']), Ok(()));
    assert_eq!(
        in_text(&[6, 0, 2, 0, 1, b'm', 4, b't', b'r', b'u', b'e']),
        Ok(())
    );
    // An attribute of an element.
    assert_eq!(in_text(&[0x28, 0, 1, 1, 1, b'k', 1, 126]), Ok(()));

    let misplaced = Err(MISPLACED.into());
    // Letters in an element and next to one, an element in a text, a value among elements.
    assert_eq!(in_text(&[4, 0, 1, 1, 1, b'x']), misplaced);
    assert_eq!(in_text(&[0x84, 1, 1, 1, b'x']), misplaced);
    assert_eq!(in_text(&[7, 0, 2, 0, 3, 1, b'e']), misplaced);
    assert_eq!(in_text(&[0x88, 1, 1, 1, 126]), misplaced);
    // Client 1 brings something that is collected already, and client 2 has seen what it was.
    let collected = after(&News::default(), None, 32, &[1, 1, 1, 0, 0, 1, 0]).unwrap();
    let inside_it = [1, 2, 2, 0, 7, 0, 1, 0, 6, 7, 0, 1, 0, 3, 1, b'e', 0];
    assert!(after(&collected, None, 32, &inside_it).is_ok());
    // Something next to a letter that has just come.
    let letter = [4, 0, 2, 0, 1, b'x'];
    let bytes = [&[1, 3, 2, 0][..], &text, &letter, &[0x87, 2, 1, 6, 0]].concat();
    let stopped = after(&one, Some(&Places::default()), 32, &bytes);
    assert_eq!(stopped.map(drop), misplaced);
}

#[test]
fn the_places_in_a_document_do_not_depend_on_the_order_of_its_clients() {
    // Client 2 comes first and is next to what client 1 wrote; then something collected, and one
    // that is next to that.
    let document = [
        &[2, 3, 2, 0][..],
        &[0x87, 1, 1, 3, 1, b'd'],
        &[0, 1],
        &[0x87, 2, 1, 3, 1, b'e'],
        &three_elements()[1..],
    ]
    .concat();
    let places = Places::of_document(&scan(&document, 100).unwrap());
    let found = [0, 1, 2].map(|clock| position(&places, id(1, clock)));
    assert_eq!(found, [Some(Parent::Document), inside(1, 0), inside(1, 0)]);
    let found = [0, 1, 2].map(|clock| position(&places, id(2, clock)));
    let gone = Some(Parent::Gone);
    assert_eq!(found, [inside(1, 0), gone, gone]);
    assert_eq!(position(&places, id(3, 0)), None);

    // Bytes that go in a circle, which no document does, end all the same.
    let circle = [
        1, 2, 1, 0, 0x87, 1, 1, 3, 1, b'a', 0x87, 1, 0, 3, 1, b'b', 0,
    ];
    let places = Places::of_document(&scan(&circle, 100).unwrap());
    assert_eq!(position(&places, id(1, 0)), Some(Parent::Gone));
}
