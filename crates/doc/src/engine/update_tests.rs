use std::collections::BTreeMap;

use super::{Attribute, Holds, Id, Place, UpdateScan, Worth, scan, utf16_len};
use crate::engine::error::Refusal;
use crate::engine::lib0::WireError;

const MANY: usize = 1_000;

/// How many clocks the first client writes.
fn length(found: &UpdateScan<'_>) -> u64 {
    let steps = found.sections[0].steps();
    steps.map(|(_, step)| step.len).sum()
}

fn refused(bytes: &[u8]) -> Refusal {
    scan(bytes, MANY).unwrap_err()
}

/// One struct by client 1 at clock 5 in the root, with these bytes as its kind and content.
fn one(kind: u8, content: &[u8]) -> Vec<u8> {
    let mut bytes = vec![1, 1, 1, 5, kind, 1, 7];
    bytes.extend_from_slice(b"default");
    bytes.extend_from_slice(content);
    bytes.push(0);
    bytes
}

#[test]
fn it_counts_clocks_as_javascript_does() {
    for text in ["", "a", "é", "字", "🔥", "a🔥é👩‍👩‍👧z"] {
        assert_eq!(utf16_len(text), text.encode_utf16().count() as u64);
    }
    let mut content = vec![6];
    content.extend_from_slice("🔥é".as_bytes());
    let update = one(4, &content);
    let found = scan(&update, MANY).unwrap();
    assert_eq!(length(&found), 3);
}

#[test]
fn it_refuses_what_no_editor_writes() {
    for (kind, content) in [
        (2, &[1, 1, b'1'][..]),
        (3, &[1, 0]),
        (5, &[2, b'{', b'}']),
        (7, &[0]),
        (7, &[1]),
        (7, &[2]),
        (7, &[4]),
        (7, &[5, 1, b'a']),
        (9, &[1, b'a', 127]),
    ] {
        assert!(
            matches!(refused(&one(kind, content)), Refusal::Unsupported(_)),
            "{kind} {content:?}"
        );
    }
    let unknown = refused(&one(11, &[]));
    assert!(matches!(
        unknown,
        Refusal::Malformed(WireError::UnknownTag { tag: 11, .. })
    ));
    let other_root = [1, 1, 1, 0, 7, 1, 1, b't', 6, 0];
    assert_eq!(refused(&other_root), Refusal::OtherRoot("t".to_owned()));
}

#[test]
fn it_reads_past_every_kind_of_value() {
    let values = [
        &[127][..],
        &[126],
        &[125, 0xff, 0x01],
        &[124, 0, 0, 0, 0],
        &[123, 0, 0, 0, 0, 0, 0, 0, 0],
        &[122, 0, 0, 0, 0, 0, 0, 0, 0],
        &[121],
        &[120],
        &[119, 1, b'a'],
        &[118, 1, 1, b'k', 120],
        &[117, 2, 120, 121],
        &[116, 2, 0xff, 0xff],
    ];
    let mut content = vec![u8::try_from(values.len()).unwrap()];
    content.extend(values.concat());
    let update = one(8, &content);
    let found = scan(&update, MANY).unwrap();
    assert_eq!(length(&found), values.len() as u64);

    let deep = |levels: usize| {
        let mut content = vec![1];
        content.extend([117, 1].repeat(levels));
        content.push(120);
        scan(&one(8, &content), MANY).map(|_| ())
    };
    assert!(deep(32).is_ok());
    assert_eq!(
        deep(33).unwrap_err(),
        Refusal::Malformed(WireError::NestedTooDeeply)
    );
}

#[test]
fn clocks_stay_within_what_javascript_can_hold() {
    let huge = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0f];
    let mut content = huge.to_vec();
    let too_large = Refusal::Malformed(WireError::NumberTooLarge);
    assert_eq!(refused(&one(1, &content)), too_large);
    content[7] = 0x07;
    assert!(scan(&one(1, &content), MANY).is_ok());
}

#[test]
fn it_notes_where_each_struct_belongs() {
    // An element in the root, a text in that, a letter in the text, a gap, one beside two others,
    // two attributes of the element, and something collected.
    let update = [
        &[1, 8, 1, 0][..],
        &[7, 1, 7],
        b"default",
        &[3, 1, b'a'],
        &[7, 0, 1, 0, 6],
        &[4, 0, 1, 1, 1, b'x'],
        &[10, 4],
        &[0xc4, 1, 2, 2, 9, 1, b'y'],
        &[0x28, 0, 1, 0, 1, b'k', 1, 119, 1, b'v'],
        &[0x28, 0, 1, 0, 1, b'n', 1, 125, 5],
        &[0, 3],
        &[0],
    ]
    .concat();
    let found = scan(&update, MANY).unwrap();
    let id = |client, clock| Id { client, clock };
    let beside = Place::Beside {
        left: Some(id(1, 2)),
        right: Some(id(2, 9)),
    };
    let expected = [
        (0, Holds::Element, Place::Root),
        (1, Holds::TextNode, Place::In(id(1, 0))),
        (2, Holds::Text("x"), Place::In(id(1, 1))),
        (3, Holds::Gap, Place::Nowhere),
        (7, Holds::Text("y"), beside),
        (
            8,
            Holds::Value(Worth::Name("v")),
            Place::Attribute(id(1, 0), Attribute::Other),
        ),
        (
            9,
            Holds::Value(Worth::Anything),
            Place::Attribute(id(1, 0), Attribute::Other),
        ),
        (10, Holds::Nothing, Place::Nowhere),
    ];
    let steps = found.sections[0].steps();
    let steps = steps.map(|(id, step)| (id.clock, step.holds, step.place));
    assert_eq!(steps.collect::<Vec<_>>(), expected);
}

/// Yjs throws on these, in every browser they are sent to.
#[test]
fn it_refuses_a_deletion_of_nothing() {
    let empty = refused(&[0, 1, 1, 1, 0, 0]);
    assert_eq!(empty, Refusal::Malformed(WireError::EmptyDeletion));
}

#[test]
fn deletions_are_the_same_however_they_are_cut_up() {
    let pieces = scan(&[0, 1, 1, 3, 5, 2, 1, 2, 3, 1], MANY).unwrap();
    let whole = scan(&[0, 1, 1, 2, 1, 3, 5, 2], MANY).unwrap();
    assert_eq!(pieces.deletions(), whole.deletions());
    assert_eq!(whole.deletions(), BTreeMap::from([(1, vec![1..4, 5..7])]));
}
