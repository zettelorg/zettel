use super::{Known, check};
use crate::engine::clocks::Clocks;
use crate::engine::error::Refusal;
use crate::engine::places::{Parent, Places};
use crate::engine::update::{Id, scan};

/// Whether an update fits a document that has these clocks.
fn fits(bytes: &[u8], known: &[(u64, u64)]) -> bool {
    let mut clocks = Clocks::default();
    for (client, clock) in known {
        clocks.raise(*client, *clock);
    }
    let known = Known {
        clocks: &clocks,
        places: None,
        nesting: 32,
    };
    match check(&scan(bytes, 1_000).unwrap(), known) {
        Ok(_) => true,
        Err(refusal) => {
            assert_eq!(refusal, Refusal::WouldWait);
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

#[test]
fn elements_are_counted_from_the_top() {
    let place = |bytes: &[u8], clocks: &Clocks, places: &Places, nesting| {
        let known = Known {
            clocks,
            places: Some(places),
            nesting,
        };
        check(&scan(bytes, 100).unwrap(), known)
    };
    let (clocks, places) = (Clocks::default(), Places::default());
    let first = place(&three_elements(), &clocks, &places, 2).unwrap();
    let found = [0, 1, 2].map(|clock| first.places.parent_of(id(1, clock)));
    assert_eq!(found, [Some(Parent::Document), inside(1, 0), inside(1, 0)]);
    let refused = place(&three_elements(), &clocks, &places, 1).unwrap_err();
    assert_eq!(refused, Refusal::NestedTooDeeply { max: 1 });

    // Client 2 goes on in the last one.
    let second = [1, 1, 2, 0, 7, 0, 1, 2, 3, 1, b'd', 0];
    let deeper = place(&second, &first.clocks, &first.places, 3).unwrap();
    assert_eq!(deeper.places.parent_of(id(2, 0)), inside(1, 2));
    let refused = place(&second, &first.clocks, &first.places, 2).unwrap_err();
    assert_eq!(refused, Refusal::NestedTooDeeply { max: 2 });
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
    let found = [0, 1, 2].map(|clock| places.parent_of(id(1, clock)));
    assert_eq!(found, [Some(Parent::Document), inside(1, 0), inside(1, 0)]);
    let found = [0, 1, 2].map(|clock| places.parent_of(id(2, clock)));
    assert_eq!(found, [inside(1, 0), None, None]);
    assert_eq!(places.parent_of(id(3, 0)), None);

    // Bytes that go in a circle, which no document does, end all the same.
    let circle = [
        1, 2, 1, 0, 0x87, 1, 1, 3, 1, b'a', 0x87, 1, 0, 3, 1, b'b', 0,
    ];
    let places = Places::of_document(&scan(&circle, 100).unwrap());
    assert_eq!(places.parent_of(id(1, 0)), None);
}
