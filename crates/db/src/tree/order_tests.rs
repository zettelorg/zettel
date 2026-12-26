use anyhow::{Context as _, Result};
use proptest::prelude::*;

use super::*;

fn position(text: &str) -> Position {
    Position::try_from(text.to_owned()).unwrap()
}

/// `a0`, `a1` and so on, where the second one is hidden from the caller.
fn four() -> [Sibling; 4] {
    ["a0", "a1", "a2", "a3"].map(|at| Sibling {
        id: PageId::generate(),
        position: position(at),
        is_readable: at != "a1",
    })
}

#[test]
fn the_neighbours_are_the_pages_that_are_there_whether_or_not_they_can_be_seen() -> Result<()> {
    let siblings = four();
    let [first, hidden, third, last] = &siblings;
    let ends = |order| {
        let gap = neighbours(&siblings, order)?;
        Some((gap.index, gap.before.cloned(), gap.after.cloned()))
    };
    let at = |sibling: &Sibling| Some(sibling.position.clone());
    let before = |sibling: &Sibling| PageOrder::Before {
        page_id: sibling.id,
    };
    let after = |sibling: &Sibling| PageOrder::After {
        page_id: sibling.id,
    };
    for (order, index, low, high) in [
        (PageOrder::First, 0, None, at(first)),
        (PageOrder::Last, 4, at(last), None),
        (before(first), 0, None, at(first)),
        (after(first), 1, at(first), at(hidden)),
        (before(third), 2, at(hidden), at(third)),
        (after(last), 4, at(last), None),
    ] {
        let found = ends(order).with_context(|| format!("{order:?}"))?;
        assert_eq!(found, (index, low, high), "{order:?}");
    }
    let page_id = PageId::generate();
    for nowhere in [
        before(hidden),
        after(hidden),
        PageOrder::Before { page_id },
        PageOrder::After { page_id },
    ] {
        assert_eq!(ends(nowhere), None, "{nowhere:?}");
    }
    Ok(())
}

#[test]
fn an_empty_place_has_one_gap() {
    let only = Gap {
        index: 0,
        before: None,
        after: None,
    };
    assert_eq!(neighbours(&[], PageOrder::First), Some(only));
    let last = neighbours(&[], PageOrder::Last);
    assert_eq!(last, neighbours(&[], PageOrder::First));
}

proptest! {
    /// Whatever is put where, the list is in the order that was asked for.
    #[test]
    fn a_list_stays_in_order(steps in prop::collection::vec((0..4_u8, any::<prop::sample::Index>()), 1..60)) {
        let mut siblings: Vec<Sibling> = Vec::new();
        for (kind, other) in steps {
            let order = match (kind, siblings.is_empty()) {
                (0, _) | (_, true) => PageOrder::First,
                (1, _) => PageOrder::Last,
                (2, _) => PageOrder::Before { page_id: other.get(&siblings).id },
                (_, _) => PageOrder::After { page_id: other.get(&siblings).id },
            };
            let gap = neighbours(&siblings, order).unwrap();
            let (index, position) = (gap.index, between(gap.before, gap.after).unwrap());
            siblings.insert(index, Sibling { id: PageId::generate(), position, is_readable: true });
            prop_assert!(siblings.is_sorted_by(|a, b| a.position < b.position));
        }
    }
}
