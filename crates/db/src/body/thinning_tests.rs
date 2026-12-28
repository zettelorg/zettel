use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;

use super::*;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const A_DAY: i64 = 24 * HOUR;

/// 1 December 2026, 00:00.
const BEGIN: i64 = 1_796_083_200;

/// A version as it is stored, in a list from the oldest to the newest.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    at: i64,
    cause: VersionCause,
    is_named: bool,
    contributors: BTreeSet<Uuid>,
    thinned: i16,
}

fn auto(at: i64) -> Kept {
    Kept {
        at,
        cause: VersionCause::Auto,
        is_named: false,
        contributors: BTreeSet::from([person(at)]),
        thinned: 0,
    }
}

/// Everybody writes one version.
fn person(at: i64) -> Uuid {
    Uuid::from_u128(u128::from(at.unsigned_abs()))
}

fn time(at: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(at).unwrap()
}

/// What [`due`] and [`Plan::carry_out`] do in the database, once.
fn thin(page: &mut Vec<Kept>, now: i64) {
    let id = |index: usize| Uuid::from_u128(u128::try_from(index).unwrap());
    let is_due = |version: &Kept| {
        let next = STEPS.get(usize::try_from(version.thinned).unwrap());
        next.is_some_and(|(from, _)| time(now) - time(version.at) >= *from)
    };
    let versions = page.iter().enumerate();
    let due = versions.filter(|(_, version)| is_due(version));
    let due = due.map(|(index, version)| {
        let next = page.get(index + 1);
        Due {
            now: time(now),
            workspace_id: Uuid::nil(),
            page_id: Uuid::nil(),
            id: id(index),
            generation: 1,
            seq: i64::try_from(index).unwrap(),
            created_at: time(version.at),
            cause: version.cause.as_str().to_owned(),
            is_named: version.is_named,
            next_id: next.map(|_| id(index + 1)),
            next_at: next.map(|next| time(next.at)),
            next_cause: next.map(|next| next.cause.as_str().to_owned()),
        }
    });
    let plan = Plan::of(due.collect()).unwrap();
    let mut kept: BTreeMap<Uuid, Kept> = (0..).map(id).zip(page.drain(..)).collect();
    for (_, gone, heir) in &plan.gone {
        let people = kept[gone].contributors.clone();
        kept.get_mut(heir).unwrap().contributors.extend(people);
    }
    for (_, gone, _) in plan.gone {
        kept.remove(&gone).unwrap();
    }
    for (_, stays, step) in plan.stay {
        kept.get_mut(&stays).unwrap().thinned = step;
    }
    page.extend(kept.into_values());
}

fn times(page: &[Kept]) -> Vec<i64> {
    page.iter().map(|version| version.at - BEGIN).collect()
}

#[test]
fn each_step_leaves_the_last_version_of_its_stretch() {
    // One a minute for two days.
    let mut page: Vec<Kept> = (0..2 * A_DAY / MINUTE)
        .map(|n| auto(BEGIN + n * MINUTE))
        .collect();
    let now = BEGIN + 2 * A_DAY;
    thin(&mut page, now);
    let (old, new): (Vec<i64>, Vec<i64>) = times(&page).into_iter().partition(|at| *at <= A_DAY);
    // The one of midnight is a day old, and the next one is of the same hour.
    let hours: Vec<_> = (1..=24).map(|hour| hour * HOUR - MINUTE).collect();
    assert_eq!(old, hours);
    // Of the last ten minutes nothing is old enough yet, but for the first of them.
    let tens = (1..144).map(|n| A_DAY + n * 10 * MINUTE - MINUTE);
    let last = (1..10).map(|n| 2 * A_DAY - 10 * MINUTE + n * MINUTE);
    let expected: Vec<_> = tens.chain(last).collect();
    assert_eq!(new, expected);

    // Nobody types any more, and the server is off for the rest of the year.
    thin(&mut page, now + 80 * A_DAY);
    assert_eq!(times(&page), [A_DAY - MINUTE, 2 * A_DAY - MINUTE]);
    thin(&mut page, now + 100 * A_DAY);
    assert_eq!(times(&page), [2 * A_DAY - MINUTE], "one for December");
    // It has all who have ever written.
    assert_eq!(page[0].contributors.len(), 2 * 24 * 60);
    assert_eq!(page[0].thinned, 4);
}

#[test]
fn a_name_keeps_a_version_and_the_newest_one_stays_without_one() {
    let mut page: Vec<Kept> = (0..5).map(|n| auto(BEGIN + n * MINUTE)).collect();
    page[1].is_named = true;
    thin(&mut page, BEGIN + 200 * A_DAY);
    assert_eq!(times(&page), [MINUTE, 4 * MINUTE]);
    // Who has written before it is known there.
    assert_eq!(page[0].contributors.len(), 2);
    // Without the name it is looked at again.
    page[0].is_named = false;
    page[0].thinned = 0;
    thin(&mut page, BEGIN + 200 * A_DAY);
    assert_eq!(times(&page), [4 * MINUTE]);
}

/// Somebody restores an old version by mistake and goes. The page gets a version of its own a minute later.
#[test]
fn the_way_back_from_a_restore_is_there_for_a_day() {
    let mut page: Vec<Kept> = (0..4).map(|n| auto(BEGIN + n * MINUTE)).collect();
    page[1].cause = VersionCause::BeforeRestore;
    page[2].cause = VersionCause::BeforeReplace;
    let (soon, later) = (BEGIN + HOUR, BEGIN + A_DAY + HOUR);
    thin(&mut page, soon);
    assert_eq!(times(&page), [2 * MINUTE, 3 * MINUTE]);
    thin(&mut page, later);
    assert_eq!(times(&page), [3 * MINUTE]);
}

proptest! {
    /// The server may be on all the time, or never but now.
    #[test]
    fn it_makes_no_difference_how_often_it_is_done(
        gaps in prop::collection::vec(1..4 * A_DAY, 1..60),
        named in prop::collection::vec(prop::bool::weighted(0.1), 60),
        looks in prop::collection::vec(1..20 * A_DAY, 0..30),
    ) {
        let mut at = BEGIN;
        let written: Vec<Kept> = gaps.iter().zip(named).map(|(gap, is_named)| {
            // Most come one after the other.
            at += if gap % 3 == 0 { *gap } else { gap % (30 * MINUTE) };
            Kept { is_named, ..auto(at) }
        }).collect();
        let end = at + 40 * A_DAY;

        let mut at_once = written.clone();
        thin(&mut at_once, end);

        let mut often: Vec<Kept> = Vec::new();
        let mut to_come = written.iter().cloned().peekable();
        let mut now = BEGIN;
        for look in looks {
            now = (now + look).min(end);
            while let Some(version) = to_come.next_if(|version| version.at <= now) {
                often.push(version);
            }
            thin(&mut often, now);
        }
        often.extend(to_come);
        thin(&mut often, end);
        prop_assert_eq!(&often, &at_once);
        thin(&mut often, end);
        prop_assert_eq!(&often, &at_once, "done again");

        // The schedule, written a second time.
        for (index, version) in written.iter().enumerate() {
            let age = end - version.at;
            let stretch: fn(OffsetDateTime) -> (i32, u16) = if age >= 90 * A_DAY {
                |at| (at.year(), u8::from(at.month()).into())
            } else {
                |at| (at.year(), at.ordinal())
            };
            prop_assert!(age >= 7 * A_DAY);
            let is_last = written.get(index + 1)
                .is_none_or(|next| stretch(time(next.at)) != stretch(time(version.at)));
            let is_kept = at_once.iter().any(|kept| kept.at == version.at);
            prop_assert_eq!(is_kept, version.is_named || is_last);
        }
        let everybody: BTreeSet<_> = at_once.iter().flat_map(|kept| &kept.contributors).collect();
        prop_assert_eq!(everybody.len(), written.len());
    }
}
