use proptest::prelude::*;

use super::*;

fn at(key: &str) -> Position {
    Position::try_from(key.to_owned()).unwrap()
}

fn key_between(before: Option<&str>, after: Option<&str>) -> Result<String, PositionError> {
    let (before, after) = (before.map(at), after.map(at));
    between(before.as_ref(), after.as_ref()).map(String::from)
}

/// The largest key without a fraction, and the smallest.
fn ends() -> (String, String) {
    (
        format!("z{}", "z".repeat(26)),
        format!("A{}", "0".repeat(26)),
    )
}

#[test]
fn known_positions() {
    for (before, after, expected) in [
        (None, None, "a0"),
        (Some("a0"), None, "a1"),
        (Some("a9"), None, "aA"),
        (Some("az"), None, "b00"),
        (Some("bzz"), None, "c000"),
        (Some("Zz"), None, "a0"),
        (Some("Yzz"), None, "Z0"),
        (Some("a0V"), None, "a1"),
        (None, Some("a0"), "Zz"),
        (None, Some("Z0"), "Yzz"),
        (None, Some("b00"), "az"),
        (None, Some("a0V"), "a0"),
        (Some("a0"), Some("a1"), "a0V"),
        (Some("a0"), Some("a0V"), "a0G"),
        (Some("a0"), Some("a2"), "a1"),
        (Some("Zz"), Some("a0"), "ZzV"),
        (Some("Zz"), Some("a1"), "a0"),
        (Some("a0"), Some("a01"), "a00V"),
        (Some("a0V"), Some("a0W"), "a0VV"),
        (Some("a0V"), Some("a0Vz"), "a0VV"),
        (Some("a0z"), Some("a1"), "a0zV"),
        (Some("a0y"), Some("a0z5"), "a0z"),
    ] {
        let found = key_between(before, after);
        assert_eq!(found.as_deref(), Ok(expected), "{before:?}, {after:?}");
    }
}

#[test]
fn there_is_room_beyond_the_last_whole_number() {
    let (last, first) = ends();
    assert_eq!(key_between(Some(&last), None), Ok(format!("{last}V")));
    let above_first = format!("{first}V");
    let found = key_between(None, Some(&above_first));
    assert_eq!(found, Ok(format!("{first}G")));
}

#[test]
fn positions_out_of_order_are_refused() {
    for (before, after) in [("a0", "a0"), ("a1", "a0"), ("a0V", "a0"), ("a0", "Zz")] {
        let refused = key_between(Some(before), Some(after));
        assert_eq!(refused, Err(PositionError::NotOrdered), "{before}, {after}");
    }
}

#[test]
fn a_position_from_elsewhere_is_refused() {
    let (_, first) = ends();
    // A head that is no letter, too few digits, a fraction that ends in 0, nothing below it.
    for strange in ["00", "b0", "a00", "a0V0", &first] {
        for (before, after) in [(Some(strange), None), (None, Some(strange))] {
            let refused = key_between(before, after);
            assert_eq!(refused, Err(PositionError::Malformed), "{strange}");
        }
    }
}

#[test]
fn a_position_never_outgrows_its_column() {
    let long = format!("a0{}1", "0".repeat(197));
    let found = key_between(Some("a0"), Some(&long));
    assert!(matches!(found, Err(PositionError::TooLong(_))), "{found:?}");
}

/// At the ends they are as short as if they came one by one, and between two they stay short, which one after the other
/// would not.
#[test]
fn several_positions_are_in_order_between_the_same_two() {
    for (before, after, longest) in [
        (None, None, 3),
        (Some("a0"), None, 3),
        (None, Some("a0"), 3),
        (Some("a0"), Some("a1"), 4),
        (Some("a0"), Some("a01"), 6),
        (Some("a0"), Some("b00"), 4),
        (Some("a0V"), Some("a3"), 5),
    ] {
        let (low, high) = (before.map(at), after.map(at));
        for count in [0, 1, 2, 7, 100] {
            let found = several_between(low.as_ref(), high.as_ref(), count).unwrap();
            assert_eq!(found.len(), count);
            let all: Vec<_> = low.iter().chain(&found).chain(&high).collect();
            assert!(all.is_sorted_by(|a, b| a < b), "{all:?}");
            let is_short = |it: &Position| it.as_str().len() <= longest;
            assert!(found.iter().all(is_short), "{found:?}");
        }
        let one = several_between(low.as_ref(), high.as_ref(), 1).unwrap();
        assert_eq!(one, [between(low.as_ref(), high.as_ref()).unwrap()]);
    }
    let refused = several_between(Some(&at("a1")), Some(&at("a0")), 2);
    assert_eq!(refused, Err(PositionError::NotOrdered));
}

#[test]
fn a_sequence_is_what_appending_gives() {
    let mut appended = Vec::new();
    for _ in 0..1000 {
        appended.push(between(appended.last(), None).unwrap());
    }
    assert_eq!(sequence(1000).unwrap(), appended);
    assert_eq!(sequence(0).unwrap(), []);
    assert!(appended.iter().all(|key| key.as_str().len() <= 4));
}

#[test]
fn a_thousand_prepends_stay_short() {
    let mut first = at("a0");
    for _ in 0..1000 {
        let before = between(None, Some(&first)).unwrap();
        assert!(before < first && before.as_str().len() <= 4, "{before:?}");
        first = before;
    }
}

/// A list that was made by inserting at `places`, each a share of the list's length then.
fn inserted(places: &[f64]) -> Vec<Position> {
    let mut keys: Vec<Position> = Vec::new();
    for place in places {
        let index = (0..=keys.len()).rfind(|index| *index as f64 <= place * keys.len() as f64);
        let index = index.unwrap();
        let before = index.checked_sub(1).and_then(|index| keys.get(index));
        let key = between(before, keys.get(index)).unwrap();
        keys.insert(index, key);
    }
    keys
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::with_cases(256)
    })]

    #[test]
    fn inserting_anywhere_keeps_the_order(places in prop::collection::vec(0.0..=1.0_f64, 500)) {
        let keys = inserted(&places);
        prop_assert!(keys.is_sorted_by(|a, b| a < b));
        prop_assert!(keys.iter().all(|key| key.as_str().bytes().all(|b| b.is_ascii_alphanumeric())));
    }

    /// Always next to the same neighbour, which is what makes keys long.
    #[test]
    fn inserting_in_one_place_keeps_the_order(low in any::<bool>(), count in 1..300_usize) {
        let (mut before, mut after) = (at("a0"), at("a1"));
        for _ in 0..count {
            let key = between(Some(&before), Some(&after)).unwrap();
            prop_assert!(before < key && key < after);
            if low { after = key } else { before = key }
        }
    }
}
