//! What is stored of a page, and what becomes of it on a bad disk.

use proptest::prelude::*;
use zettel_meaning::{
    Damaged, MadeBy, OfAnotherModel, OfComments, OfText, PassageVector, Passages, QueryVector,
    Size, Stored, cut,
};

use crate::support::body;

fn made_by() -> MadeBy {
    MadeBy::model(Size::BUILT_IN, &["model"])
}

fn read_as(made_by: MadeBy, passages: &[u8]) -> Result<Passages<OfText>, Damaged> {
    let mark = made_by.to_stored();
    let read = Stored { mark, passages }.read(made_by)?;
    Ok(read.expect("it was made as it is made now"))
}

fn read(passages: &[u8]) -> Result<Passages<OfText>, Damaged> {
    read_as(made_by(), passages)
}

fn passages_by(made_by: MadeBy, count: usize) -> Passages<OfText> {
    let text: String = (0..count).map(|n| format!("# Heading {n}\n")).collect();
    let blocks = body(&text);
    let pieces = cut("Title", blocks.iter().copied());
    let mut passages = Passages::none(made_by);
    for (piece, n) in pieces.zip(1_u16..) {
        let numbers: Vec<f32> = (1..=made_by.size().numbers())
            .map(|at| f32::from(u16::try_from(at * usize::from(n) % 101).unwrap()) - 50.0)
            .collect();
        let vector = PassageVector::of(made_by, &numbers).unwrap();
        passages.push(piece.hash(), &vector).unwrap();
    }
    passages
}

fn passages(count: usize) -> Passages<OfText> {
    passages_by(made_by(), count)
}

#[test]
fn what_is_stored_comes_back() {
    for count in [1, 2, 300] {
        let passages = passages(count);
        assert_eq!(passages.len(), count);
        let stored = passages.to_stored();
        assert_eq!(stored.len(), 400 * passages.len() + 6);
        assert_eq!(read(&stored), Ok(passages));
    }
    let none = Passages::none(made_by());
    assert_eq!(read(&none.to_stored()), Ok(none));
}

/// The other models say how many numbers there are.
#[test]
fn numbers_of_any_size_come_back() {
    for size in [64, 768, 1_024, 2_560, 4_096] {
        let made_by = MadeBy::model(Size::new(size).unwrap(), &["another"]);
        let passages = passages_by(made_by, 3);
        let stored = passages.to_stored();
        assert_eq!(stored.len(), (16 + size) * 3 + 8);
        assert_eq!(read_as(made_by, &stored), Ok(passages.clone()));
        let mark = made_by.to_stored();
        let stored = Stored {
            mark,
            passages: &stored,
        };
        assert_eq!(stored.inspect::<OfText>(), Ok(()));
        // It counts as much as it takes, or the memory of the server would be used up without a word.
        assert!(passages.memory() >= 3 * (16 + 4 + size) + 192);
    }
}

#[test]
fn a_piece_that_says_the_same_is_found() {
    let passages = passages(3);
    let second = passages.hashes().nth(1).unwrap();
    assert_eq!(passages.vectors(second).count(), 1);
    let other = cut("Another", []).next().unwrap();
    assert_eq!(passages.vectors(other.hash()).count(), 0);
}

#[test]
fn what_another_model_has_made_goes_into_no_list_of_this_one() {
    let other = MadeBy::model(Size::BUILT_IN, &["another"]);
    let vector = PassageVector::of(other, &[0.5; 384]).unwrap();
    let mut passages = passages(1);
    let hash = passages.hashes().next().unwrap();
    assert_eq!(passages.push(hash, &vector), Err(OfAnotherModel));
    assert_eq!(passages.len(), 1);
}

/// Numbers of another model would be compared with a question of this one, and what somebody has said would be found by
/// people who are told nothing of it.
#[test]
fn what_is_of_another_model_or_of_the_other_column_is_not_read() {
    let stored = passages(2).to_stored();
    let passages = Stored {
        mark: made_by().to_stored(),
        passages: &stored,
    };
    let other = MadeBy::model(Size::BUILT_IN, &["another"]);
    assert_eq!(passages.read::<OfText>(other), Ok(None));
    assert_eq!(passages.inspect::<OfText>(), Ok(()));
    assert_eq!(passages.read::<OfComments>(made_by()), Err(Damaged::Format));
    assert_eq!(passages.inspect::<OfComments>(), Err(Damaged::Format));
    // The mark is of another size than the numbers.
    let larger = MadeBy::model(Size::new(768).unwrap(), &["larger"]);
    let passages = Stored {
        mark: larger.to_stored(),
        passages: &stored,
    };
    assert_eq!(passages.read::<OfText>(larger), Err(Damaged::Numbers));
}

#[test]
fn a_vector_that_was_stored_is_as_near_as_before() {
    let passages = passages(3);
    let again = read(&passages.to_stored()).unwrap();
    let query = QueryVector::of(made_by(), &[0.5; 384]).unwrap();
    let cosines = |of: &Passages<OfText>| query.cosines(of).unwrap().collect::<Vec<_>>();
    assert_eq!(cosines(&passages), cosines(&again));
    assert_eq!(cosines(&passages).len(), 3);
    let other = MadeBy::model(Size::BUILT_IN, &["another"]);
    let other = QueryVector::of(other, &[0.5; 384]).unwrap();
    assert!(other.cosines(&again).is_none());
}

#[test]
fn damage_says_what_it_is() {
    let stored = passages(2).to_stored();
    let refused = |stored: &[u8]| read(stored).unwrap_err();
    assert_eq!(refused(&[]), Damaged::Length);
    assert_eq!(refused(&stored[..1]), Damaged::Length);
    assert_eq!(refused(&stored[..stored.len() - 1]), Damaged::Length);
    // Whole entries are missing: only the checksum tells.
    assert_eq!(refused(&stored[..406]), Damaged::Checksum);
    let mut other = stored.clone();
    other[0] = 9;
    assert_eq!(refused(&other), Damaged::Format);
    // Whoever wrote this knew the checksum, and not that a vector is never zero.
    let mut zeros = vec![0; 402];
    (zeros[0], zeros[1]) = (1, 1);
    zeros.extend(crc32fast::hash(&zeros).to_le_bytes());
    assert_eq!(refused(&zeros), Damaged::Numbers);
}

proptest! {
    #[test]
    fn one_changed_bit_is_noticed(at in 0..806_usize * 8) {
        let mut stored = passages(2).to_stored();
        stored[at / 8] ^= 1 << (at % 8);
        prop_assert!(read(&stored).is_err());
    }

    #[test]
    fn any_bytes_are_read_or_refused(mut bytes in prop::collection::vec(any::<u8>(), 0..1300), fits: bool) {
        if fits {
            bytes.splice(0..0, [1, 1]);
            bytes.extend(crc32fast::hash(&bytes).to_le_bytes());
        }
        if let Ok(passages) = read(&bytes) {
            prop_assert_eq!(passages.to_stored(), bytes);
        }
    }
}
