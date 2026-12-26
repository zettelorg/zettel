use std::collections::BTreeMap;

use super::{UpdateScan, scan, utf16_len};
use crate::engine::error::Refusal;
use crate::engine::wire::WireError;

const MANY: usize = 1_000;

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

fn waits(found: &UpdateScan, known: &[(u64, u64)]) -> bool {
    let known: BTreeMap<_, _> = known.iter().copied().collect();
    found.would_wait(|client| known.get(&client).copied().unwrap_or(0))
}

#[test]
fn it_counts_clocks_as_javascript_does() {
    for text in ["", "a", "é", "字", "🔥", "a🔥é👩‍👩‍👧z"] {
        assert_eq!(utf16_len(text), text.encode_utf16().count() as u64);
    }
    let mut content = vec![6];
    content.extend_from_slice("🔥é".as_bytes());
    let found = scan(&one(4, &content), MANY).unwrap();
    assert_eq!(found.ends(), BTreeMap::from([(1, 8)]));
    assert!(!found.adds_types);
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
    let found = scan(&one(8, &content), MANY).unwrap();
    assert_eq!(found.ends(), BTreeMap::from([(1, 5 + values.len() as u64)]));

    let deep = |levels: usize| {
        let mut content = vec![1];
        content.extend([117, 1].repeat(levels));
        content.push(120);
        scan(&one(8, &content), MANY)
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
fn an_update_waits_for_what_comes_before_it() {
    // Clock 5 to 7 of client 1.
    let found = scan(&one(1, &[2]), MANY).unwrap();
    assert!(waits(&found, &[]));
    assert!(waits(&found, &[(1, 4)]));
    assert!(!waits(&found, &[(1, 5)]));
    assert!(!waits(&found, &[(1, 9)]));
}

#[test]
fn an_update_waits_for_what_it_refers_to() {
    // Two structs by client 1: one after clock 3 of client 2, one after its own first.
    let bytes = [1, 2, 1, 0, 0x81, 2, 3, 1, 0x81, 1, 0, 1, 0];
    let found = scan(&bytes, MANY).unwrap();
    assert!(waits(&found, &[]));
    assert!(waits(&found, &[(2, 3)]));
    assert!(!waits(&found, &[(2, 4)]));
}

#[test]
fn an_update_waits_for_what_it_deletes_and_for_what_it_skips() {
    let deletes = scan(&[0, 1, 1, 1, 3, 2], MANY).unwrap();
    assert!(waits(&deletes, &[(1, 4)]));
    assert!(!waits(&deletes, &[(1, 5)]));

    // One clock, four skipped, one more.
    let skips = scan(&[1, 3, 1, 0, 0, 1, 10, 4, 0, 1, 0], MANY).unwrap();
    assert!(waits(&skips, &[]));
    assert!(waits(&skips, &[(1, 4)]));
    assert!(!waits(&skips, &[(1, 5)]));
}

#[test]
fn deletions_are_the_same_however_they_are_cut_up() {
    let pieces = scan(&[0, 1, 1, 4, 5, 2, 1, 2, 3, 1, 9, 0], MANY).unwrap();
    let whole = scan(&[0, 1, 1, 2, 1, 3, 5, 2], MANY).unwrap();
    assert_eq!(pieces.deletions(), whole.deletions());
    assert_eq!(
        whole.deletions(),
        BTreeMap::from([(1, vec![(1, 4), (5, 7)])])
    );
}
