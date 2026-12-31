use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use sqlx::types::time::OffsetDateTime;
use zettel_api::{PageId, PropertyId};

use super::super::facts::Fact;
use super::*;

const NUMBER: PropertyId = PropertyId(Uuid::from_u128(1));
const STATUS: PropertyId = PropertyId(Uuid::from_u128(2));

fn row(at: u128, number: Option<f64>, option: Option<Uuid>) -> Facts {
    let mut of = BTreeMap::new();
    if number.is_some() {
        let fact = Fact {
            number,
            ..Fact::default()
        };
        of.insert(NUMBER, fact);
    }
    if let Some(option) = option {
        let fact = Fact {
            things: BTreeSet::from([option]),
            ..Fact::default()
        };
        of.insert(STATUS, fact);
    }
    Facts {
        id: PageId(Uuid::from_u128(at)),
        position: format!("a{at:04}"),
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
        created_by: None,
        is_untitled: false,
        title_key: None,
        hits: BTreeSet::new(),
        of,
    }
}

fn by(sorts: &[(Subject, Direction)]) -> Resolved {
    Resolved {
        sorts: sorts.to_vec(),
        ..Resolved::default()
    }
}

const BY_NUMBER: Subject = Subject::Property(NUMBER, PropertyKind::Number);
const BY_STATUS: Subject = Subject::Property(STATUS, PropertyKind::Select);

fn sorted(setup: &Resolved, options: &[(OptionId, &str)], rows: &[Facts]) -> Vec<u128> {
    let options = options.iter().map(|(id, at)| (*id, (*at).to_owned()));
    let sorting = Sorting::new(setup, options.collect());
    let mut rows: Vec<Standing> = rows.iter().map(|row| sorting.standing(row)).collect();
    rows.sort_by(|one, other| sorting.compare(one, other));
    rows.iter().map(|it| it.id.as_u128()).collect()
}

#[test]
fn a_row_without_a_value_comes_last_in_both_directions() {
    let rows = [
        row(1, None, None),
        row(2, Some(2.0), None),
        row(3, Some(-1.0), None),
        row(4, None, None),
    ];
    let up = by(&[(BY_NUMBER, Direction::Ascending)]);
    assert_eq!(sorted(&up, &[], &rows), [3, 2, 1, 4]);
    let down = by(&[(BY_NUMBER, Direction::Descending)]);
    assert_eq!(sorted(&down, &[], &rows), [2, 3, 1, 4]);
    assert_eq!(sorted(&by(&[]), &[], &rows), [1, 2, 3, 4]);
}

#[test]
fn options_are_in_the_order_of_their_property() {
    // Their ids say nothing about their order.
    let ids = [3, 1, 2].map(Uuid::from_u128);
    let status: Vec<_> = ids
        .map(OptionId)
        .into_iter()
        .zip(["a0", "a1", "a2"])
        .collect();
    let rows = [
        row(1, Some(1.0), Some(ids[2])),
        row(2, Some(1.0), Some(ids[0])),
        row(3, Some(2.0), Some(ids[0])),
    ];
    let setup = by(&[
        (BY_STATUS, Direction::Ascending),
        (BY_NUMBER, Direction::Descending),
    ]);
    assert_eq!(sorted(&setup, &status, &rows), [3, 2, 1]);
}

/// The place of an option that has moved is where it is now, and one that is gone leaves its own.
#[test]
fn a_place_goes_with_its_option() {
    let (here, gone) = (OptionId(Uuid::from_u128(1)), OptionId(Uuid::from_u128(2)));
    let setup = by(&[(BY_STATUS, Direction::Ascending)]);
    let sorting = |options: &[(OptionId, &str)]| {
        let options = options.iter().map(|(id, at)| (*id, (*at).to_owned()));
        Sorting::new(&setup, options.collect())
    };
    let before = sorting(&[(here, "a1"), (gone, "a2")]);
    let after = sorting(&[(here, "a9")]);
    let [stood, was] = [here, gone].map(|option| before.standing(&row(1, None, Some(option.0))));
    let now = after.standing(&row(1, None, Some(here.0)));
    assert_eq!(after.now(stood), now);
    assert_eq!(after.now(was.clone()), was);
}

#[test]
fn a_place_is_good_in_its_own_list_alone() {
    let setup = by(&[(BY_NUMBER, Direction::Ascending)]);
    let sorting = Sorting::new(&setup, BTreeMap::new());
    let standing = sorting.standing(&row(1, Some(0.1), None));
    let list = ListName::new(&setup, None, ()).unwrap();
    let place = list.after(&standing).unwrap();
    assert_eq!(list.read(&place, 1).unwrap(), standing);
    let other_way = by(&[(BY_NUMBER, Direction::Descending)]);
    for other in [
        ListName::new(&other_way, None, ()).unwrap(),
        ListName::new(&setup, Some(RowGroup::None), ()).unwrap(),
        ListName::new(&setup, None, "a day").unwrap(),
    ] {
        assert!(other.read(&place, 1).is_err());
    }
    let made_up = RowPlace::try_from("abc".to_owned()).unwrap();
    assert!(list.read(&made_up, 1).is_err());
}

/// The longest names that something is sorted by, three of them.
#[test]
fn a_place_has_room_for_whatever_rows_are_sorted_by() {
    let long = "\u{1f41f}".repeat(100);
    let standing = Standing {
        keys: vec![Key::Text(long); 3],
        position: "a".repeat(200),
        id: Uuid::now_v7(),
    };
    let list = ListName::new(&by(&[]), None, ()).unwrap();
    assert!(list.after(&standing).is_ok());
}

proptest! {
    /// Whatever the rows are, the order is total, and a list that is asked for in parts has every row once.
    #[test]
    fn parts_have_every_row_once(
        numbers in prop::collection::vec(prop::option::of(-2..2_i8), 0..12),
        down in any::<bool>(),
        size in 1..4_usize,
    ) {
        let direction = if down { Direction::Descending } else { Direction::Ascending };
        let setup = by(&[(BY_NUMBER, direction)]);
        let sorting = Sorting::new(&setup, BTreeMap::new());
        let rows = (1..).zip(&numbers).map(|(at, number)| row(at, number.map(f64::from), None));
        let mut all: Vec<Standing> = rows.map(|row| sorting.standing(&row)).collect();
        for one in &all {
            for other in &all {
                let there = sorting.compare(one, other);
                prop_assert_eq!(there.is_eq(), one.id == other.id);
                prop_assert_eq!(there.reverse(), sorting.compare(other, one));
            }
        }
        all.sort_by(|one, other| sorting.compare(one, other));
        let list = ListName::new(&setup, None, ()).unwrap();
        let mut found: Vec<Standing> = Vec::new();
        loop {
            let after = found.last().map(|last| {
                let place = list.after(last).unwrap();
                list.read(&place, 1).unwrap()
            });
            let begin = after.map_or(0, |after| {
                all.partition_point(|it| sorting.compare(it, &after).is_le())
            });
            let part = &all[begin..all.len().min(begin + size)];
            if part.is_empty() {
                break;
            }
            found.extend_from_slice(part);
        }
        prop_assert_eq!(found, all);
    }
}
