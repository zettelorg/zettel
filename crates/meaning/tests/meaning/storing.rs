//! What is stored of a page, and what becomes of it on a bad disk.

use proptest::prelude::*;
use zettel_meaning::{Damaged, NUMBERS, Passage, PassageVector, Passages, QueryVector, cut};

use crate::support::body;

fn passages(count: usize) -> Passages {
    let text: String = (0..count).map(|n| format!("# Heading {n}\n")).collect();
    let blocks = body(&text);
    let pieces = cut("Title", blocks.iter().copied());
    let passages = pieces.zip(1_u16..).map(|(piece, n)| {
        let numbers: Vec<f32> = (1..=NUMBERS)
            .map(|at| f32::from(u16::try_from(at * usize::from(n) % 101).unwrap()) - 50.0)
            .collect();
        Passage {
            hash: piece.hash(),
            vector: PassageVector::of(&numbers).unwrap(),
        }
    });
    Passages(passages.collect())
}

#[test]
fn what_is_stored_comes_back() {
    for count in [1, 2, 300] {
        let passages = passages(count);
        assert_eq!(passages.0.len(), count);
        let stored = passages.to_stored();
        assert_eq!(stored.len(), 400 * count + 5);
        assert_eq!(Passages::from_stored(&stored), Ok(passages));
    }
    let none = Passages::default();
    assert_eq!(Passages::from_stored(&none.to_stored()), Ok(none));
}

#[test]
fn a_piece_that_says_the_same_is_found() {
    let passages = passages(3);
    let second = &passages.0[1];
    assert_eq!(passages.vector(second.hash), Some(&second.vector));
    let other = cut("Another", []).next().unwrap();
    assert_eq!(passages.vector(other.hash()), None);
}

#[test]
fn a_vector_that_was_stored_is_as_near_as_before() {
    let passages = passages(3);
    let again = Passages::from_stored(&passages.to_stored()).unwrap();
    let query = QueryVector::of(&[0.5; NUMBERS]).unwrap();
    for (before, after) in passages.0.iter().zip(&again.0) {
        assert_eq!(query.cosine(&before.vector), query.cosine(&after.vector));
    }
}

#[test]
fn damage_says_what_it_is() {
    let stored = passages(2).to_stored();
    let read = |stored: &[u8]| Passages::from_stored(stored).unwrap_err();
    assert_eq!(read(&[]), Damaged::Length);
    assert_eq!(read(&stored[..1]), Damaged::Length);
    assert_eq!(read(&stored[..stored.len() - 1]), Damaged::Length);
    // Whole entries are missing: only the checksum tells.
    assert_eq!(read(&stored[..405]), Damaged::Checksum);
    let mut other = stored.clone();
    other[0] = 9;
    assert_eq!(read(&other), Damaged::Format);
    // Whoever wrote this knew the checksum, and not that a vector is never zero.
    let mut zeros = vec![0; 401];
    zeros[0] = 1;
    zeros.extend(crc32fast::hash(&zeros).to_le_bytes());
    assert_eq!(read(&zeros), Damaged::Numbers);
}

proptest! {
    #[test]
    fn one_changed_bit_is_noticed(at in 0..805_usize * 8) {
        let mut stored = passages(2).to_stored();
        stored[at / 8] ^= 1 << (at % 8);
        prop_assert!(Passages::from_stored(&stored).is_err());
    }

    #[test]
    fn any_bytes_are_read_or_refused(mut bytes in prop::collection::vec(any::<u8>(), 0..1300), fits: bool) {
        if fits {
            bytes.insert(0, 1);
            bytes.extend(crc32fast::hash(&bytes).to_le_bytes());
        }
        if let Ok(passages) = Passages::from_stored(&bytes) {
            prop_assert_eq!(passages.to_stored(), bytes);
        }
    }
}
