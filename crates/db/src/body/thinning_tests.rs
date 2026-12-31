use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;

use super::*;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const A_DAY: i64 = 24 * HOUR;

/// 1 December 2026, 00:00.
const BEGIN: i64 = 1_796_083_200;

/// In which way somebody wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Wrote {
    Themselves,
    ThroughAProgram,
}

/// A version as it is stored, in a list from the oldest to the newest.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    at: i64,
    cause: VersionCause,
    is_named: bool,
    contributors: BTreeSet<(Uuid, Wrote)>,
    thinned: i16,
}

impl Version {
    fn is_by_a_person(&self) -> bool {
        let mut ways = self.contributors.iter().map(|(_, wrote)| wrote);
        ways.any(|wrote| *wrote == Wrote::Themselves)
    }

    /// The same, but a program has written it.
    fn through_a_program(self) -> Self {
        let contributors = BTreeSet::from([(person(self.at), Wrote::ThroughAProgram)]);
        Self {
            contributors,
            ..self
        }
    }

    fn kept_as(self, cause: VersionCause) -> Self {
        Self { cause, ..self }
    }
}

fn auto(at: i64) -> Version {
    Version {
        at,
        cause: VersionCause::Auto,
        is_named: false,
        contributors: BTreeSet::from([(person(at), Wrote::Themselves)]),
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
fn thin(page: &mut Vec<Version>, now: i64) {
    let id = |index: usize| Uuid::from_u128(u128::try_from(index).unwrap());
    let is_due = |version: &Version| {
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
            by_a_person: version.is_by_a_person(),
            next_id: next.map(|_| id(index + 1)),
            next_at: next.map(|next| time(next.at)),
        }
    });
    let plan = Plan::of(due.collect()).unwrap();
    let mut kept: BTreeMap<Uuid, Version> = (0..).map(id).zip(page.drain(..)).collect();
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

fn times(page: &[Version]) -> Vec<i64> {
    page.iter().map(|version| version.at - BEGIN).collect()
}

#[test]
fn each_step_leaves_the_last_version_of_its_stretch() {
    // One a minute for two days.
    let mut page: Vec<Version> = (0..2 * A_DAY / MINUTE)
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
    let mut page: Vec<Version> = (0..5).map(|n| auto(BEGIN + n * MINUTE)).collect();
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

/// A program writes a page anew, and twice more a minute later each time. What the person had written is in the first
/// version, and only that one is worth a place after a week.
#[test]
fn the_way_back_to_what_a_person_wrote_is_there_for_90_days() {
    let at = |n: i64| auto(BEGIN + n * MINUTE);
    let mut page = vec![
        at(0).kept_as(VersionCause::BeforeReplace),
        at(1)
            .through_a_program()
            .kept_as(VersionCause::BeforeReplace),
        at(2)
            .through_a_program()
            .kept_as(VersionCause::BeforeRestore),
        at(3)
            .through_a_program()
            .kept_as(VersionCause::BeforeRestart),
        at(4).through_a_program(),
    ];
    for later in [HOUR, A_DAY + HOUR, 7 * A_DAY - 1] {
        thin(&mut page, BEGIN + later);
        assert_eq!(page.len(), 5, "after {later} s");
    }
    for later in [8 * A_DAY, 60 * A_DAY, 90 * A_DAY - 1] {
        thin(&mut page, BEGIN + later);
        assert_eq!(times(&page), [0, 4 * MINUTE], "after {later} s");
    }
    thin(&mut page, BEGIN + 91 * A_DAY);
    assert_eq!(times(&page), [4 * MINUTE]);
}

/// A program that writes a page anew every ten minutes, for two months.
#[test]
fn a_program_alone_does_not_fill_the_disk() {
    let every = 10 * MINUTE;
    let days = 60;
    let mut page: Vec<_> = (0..days * A_DAY / every)
        .map(|n| auto(BEGIN + n * every).through_a_program())
        .map(|version| version.kept_as(VersionCause::BeforeReplace))
        .collect();
    page[0] = auto(BEGIN).kept_as(VersionCause::BeforeReplace);
    thin(&mut page, BEGIN + days * A_DAY);
    let a_week = usize::try_from(7 * A_DAY / every).unwrap();
    let last_weeks = usize::try_from(days - 7).unwrap();
    // One for each day, those of the last week, and what a person had written before all that.
    assert!(page.len() <= a_week + last_weeks + 2, "{}", page.len());
    assert_eq!(times(&page)[0], 0);
}

/// What a person has typed gets a version of its own, and a program adds a line before it replaces the text. The first
/// version goes after ten minutes, and the second one is the way back to both.
#[test]
fn what_a_person_wrote_counts_for_the_version_that_has_it_now() {
    let kept = |n: i64| auto(BEGIN + n * MINUTE).through_a_program();
    let written = vec![
        auto(BEGIN),
        kept(1).kept_as(VersionCause::BeforeReplace),
        kept(2),
    ];
    let mut often = written.clone();
    for later in [HOUR, 2 * A_DAY] {
        thin(&mut often, BEGIN + later);
        assert_eq!(times(&often), [MINUTE, 2 * MINUTE], "after {later} s");
    }
    thin(&mut often, BEGIN + 30 * A_DAY);
    let mut at_once = written;
    thin(&mut at_once, BEGIN + 30 * A_DAY);
    assert_eq!(times(&at_once), [MINUTE, 2 * MINUTE]);
    assert_eq!(often, at_once);
}

/// Why a version is kept, for one of ten numbers. Most are kept because time passes.
fn why(number: usize) -> VersionCause {
    match number {
        0 => VersionCause::BeforeReplace,
        1 => VersionCause::BeforeRestore,
        2 => VersionCause::BeforeRestart,
        _ => VersionCause::Auto,
    }
}

proptest! {
    /// The server may be on all the time, or never but now.
    #[test]
    fn it_makes_no_difference_how_often_it_is_done(
        gaps in prop::collection::vec(1..4 * A_DAY, 1..60),
        named in prop::collection::vec(prop::bool::weighted(0.1), 60),
        whys in prop::collection::vec(0..10_usize, 60),
        programs in prop::collection::vec(prop::bool::ANY, 60),
        looks in prop::collection::vec(1..20 * A_DAY, 0..30),
    ) {
        let mut at = BEGIN;
        let written: Vec<Version> = gaps.iter().zip(named).zip(whys).zip(programs).map(|(((gap, is_named), number), is_program)| {
            // Most come one after the other.
            at += if gap % 3 == 0 { *gap } else { gap % (30 * MINUTE) };
            let version = Version { is_named, cause: why(number), ..auto(at) };
            if is_program { version.through_a_program() } else { version }
        }).collect();
        let end = at + 40 * A_DAY;

        let mut at_once = written.clone();
        thin(&mut at_once, end);

        let mut often: Vec<Version> = Vec::new();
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

        // The schedule, written a second time. What a person wrote goes along until a version stays for a week.
        let mut is_by_a_person = false;
        for (index, version) in written.iter().enumerate() {
            let age = end - version.at;
            prop_assert!(age >= 7 * A_DAY);
            is_by_a_person |= version.is_by_a_person();
            let next = written.get(index + 1).map(|next| time(next.at));
            let this = time(version.at);
            let ends_its_day = next.is_none_or(|next| next.date() != this.date());
            let ends_its_month =
                next.is_none_or(|next| (next.year(), next.month()) != (this.year(), this.month()));
            let is_way_back = version.cause != VersionCause::Auto && is_by_a_person;
            let stays_a_week = version.is_named || ends_its_day || is_way_back;
            if stays_a_week {
                is_by_a_person = false;
            }
            let expected = if age >= 90 * A_DAY {
                version.is_named || ends_its_month
            } else {
                stays_a_week
            };
            let is_kept = at_once.iter().any(|kept| kept.at == version.at);
            prop_assert_eq!(is_kept, expected, "{:?} at {}", version, index);
        }
        let everybody: BTreeSet<_> = at_once.iter().flat_map(|kept| &kept.contributors).collect();
        prop_assert_eq!(everybody.len(), written.len());
    }
}
