use anyhow::Result;
use proptest::prelude::*;

use super::*;

const UNKNOWN: Refusal = Refusal::NOT_A_SIBLING;

fn others(positions: &[&str]) -> Vec<Other> {
    let other = |position: &&str| Other {
        id: PageId::generate(),
        position: Position::try_from((*position).to_owned()).unwrap(),
        is_shown: true,
    };
    positions.iter().map(other).collect()
}

fn before(other: &Other) -> PageOrder {
    PageOrder::Before { page_id: other.id }
}

fn after(other: &Other) -> PageOrder {
    PageOrder::After { page_id: other.id }
}

/// The second one is hidden from the caller, and in the way all the same.
#[test]
fn a_page_goes_between_the_pages_that_are_there_whether_or_not_they_can_be_seen() -> Result<()> {
    let mut others = others(&["a0", "a1", "a2", "a3"]);
    others[1].is_shown = false;
    for (order, low, high) in [
        (PageOrder::First, "", "a0"),
        (PageOrder::Last, "a3", "b"),
        (before(&others[0]), "", "a0"),
        (after(&others[0]), "a0", "a1"),
        (before(&others[2]), "a1", "a2"),
        (after(&others[2]), "a2", "a3"),
        (after(&others[3]), "a3", "b"),
    ] {
        let found = place(&others, order, UNKNOWN)?;
        let at = found.position.as_str();
        assert!(low < at && at < high, "{order:?}: {at}");
        assert_eq!(found.renumbered, []);
    }
    Ok(())
}

#[test]
fn only_a_page_that_is_there_and_shown_can_be_named() {
    let mut others = others(&["a0", "a1"]);
    others[1].is_shown = false;
    let page_id = PageId::generate();
    for order in [
        before(&others[1]),
        after(&others[1]),
        PageOrder::Before { page_id },
        PageOrder::After { page_id },
    ] {
        let refused = place(&others, order, UNKNOWN);
        assert!(
            matches!(refused, Err(DbError::Refused(UNKNOWN))),
            "{refused:?}"
        );
    }
}

#[test]
fn an_empty_list_has_one_place() -> Result<()> {
    let first = place(&[], PageOrder::First, UNKNOWN)?;
    assert_eq!(first.position.as_str(), "a0");
    assert_eq!(first, place(&[], PageOrder::Last, UNKNOWN)?);
    Ok(())
}

/// Next to a position of 64 characters, and to one of 200, which has no room behind it at all.
#[test]
fn without_room_all_get_new_positions_in_the_same_order() -> Result<()> {
    for (length, is_too_long) in [(63, false), (64, true), (200, true)] {
        let long = format!("a0{}1", "0".repeat(length - 3));
        let others = others(&["Zz", "a0", &long, "a1"]);
        let found = place(&others, after(&others[1]), UNKNOWN)?;
        assert_eq!(!found.renumbered.is_empty(), is_too_long, "{length}");
        if !is_too_long {
            continue;
        }
        let mut all = found.renumbered;
        let ids: Vec<PageId> = all.iter().map(|(page, _)| *page).collect();
        assert!(ids.iter().eq(others.iter().map(|other| &other.id)));
        all.insert(2, (PageId::generate(), found.position));
        let positions: Vec<&str> = all.iter().map(|(_, at)| at.as_str()).collect();
        assert_eq!(positions, ["a0", "a1", "a2", "a3", "a4"]);
    }
    Ok(())
}

proptest! {
    /// Whatever is put where, the list is in the order that was asked for.
    #[test]
    fn a_list_stays_in_order(steps in prop::collection::vec((0..4_u8, any::<prop::sample::Index>()), 1..150)) {
        let mut all: Vec<Other> = Vec::new();
        for (kind, other) in steps {
            let (order, index) = match (kind, all.is_empty()) {
                (0, _) | (_, true) => (PageOrder::First, 0),
                (1, _) => (PageOrder::Last, all.len()),
                (2, _) => (before(other.get(&all)), other.index(all.len())),
                (_, _) => (after(other.get(&all)), other.index(all.len()) + 1),
            };
            let found = place(&all, order, UNKNOWN).unwrap();
            for (other, (id, position)) in all.iter_mut().zip(found.renumbered) {
                prop_assert_eq!(other.id, id);
                other.position = position;
            }
            all.insert(index, Other { id: PageId::generate(), position: found.position, is_shown: true });
            prop_assert!(all.is_sorted_by(|a, b| a.position < b.position));
            prop_assert!(all.iter().all(|other| other.position.as_str().len() <= LONGEST));
        }
    }
}
