use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use zettel_api::{CellNumber, PageId, PropertyId};

use super::*;
use crate::databases::read_span;

const NUMBER: PropertyId = PropertyId(Uuid::from_u128(1));
const DATE: PropertyId = PropertyId(Uuid::from_u128(2));
const PEOPLE: PropertyId = PropertyId(Uuid::from_u128(3));

fn row() -> Facts {
    Facts {
        id: PageId::generate(),
        position: "a0".to_owned(),
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
        created_by: None,
        is_untitled: false,
        title_key: None,
        hits: BTreeSet::new(),
        of: BTreeMap::new(),
    }
}

fn day(text: &str) -> Day {
    Day::read(text).unwrap()
}

fn asker() -> Asker {
    Asker {
        me: Uuid::from_u128(77),
        today: day("2026-05-10"),
    }
}

fn setup(fits: Fits, tests: Vec<Test>) -> Resolved {
    Resolved {
        tests: Tests { fits, tests },
        ..Resolved::default()
    }
}

fn holds_alone(test: Test, row: &Facts) -> bool {
    asker().fits(&setup(Fits::All, vec![test]), row)
}

fn number(is: Comparison, with: f64) -> Test {
    Test {
        subject: Subject::Property(NUMBER, PropertyKind::Number),
        is,
        with: Operand::Number(CellNumber::try_from(with).unwrap()),
    }
}

fn with_number(number: f64) -> Facts {
    let fact = Fact {
        number: Some(number),
        ..Fact::default()
    };
    Facts {
        of: BTreeMap::from([(NUMBER, fact)]),
        ..row()
    }
}

fn on(first: &str, last: &str) -> Facts {
    let fact = Fact {
        days: Some((day(first), day(last))),
        ..Fact::default()
    };
    Facts {
        of: BTreeMap::from([(DATE, fact)]),
        ..row()
    }
}

fn days_test(is: Comparison, span: &str) -> Test {
    Test {
        subject: Subject::Property(DATE, PropertyKind::Date),
        is,
        with: Operand::Days(read_span(span).unwrap()),
    }
}

#[test]
fn days_are_compared_by_all_that_they_touch() {
    let row = on("2026-05-08", "2026-05-12");
    for (is, span, expected) in [
        (Comparison::Exactly, "2026-05-08", true),
        (Comparison::Exactly, "today", true),
        (Comparison::Exactly, "2026-05-13", false),
        (Comparison::Not, "today", false),
        (Comparison::Before, "2026-05-13", true),
        (Comparison::Before, "2026-05-12", false),
        (Comparison::After, "2026-05-07", true),
        (Comparison::After, "2026-05-08", false),
        (Comparison::Within, "today+2/today+9", true),
        (Comparison::Within, "today+3/today+9", false),
    ] {
        let test = days_test(is, span);
        assert_eq!(holds_alone(test, &row), expected, "{is:?} {span}");
    }
}

#[test]
fn what_denies_something_is_true_without_a_value_and_nothing_else_is() {
    let empty = row();
    let things = |is| Test {
        subject: Subject::Property(PEOPLE, PropertyKind::Person),
        is,
        with: Operand::Things(Things {
            ids: BTreeSet::new(),
            me: true,
        }),
    };
    let presence = |is| Test {
        subject: Subject::Property(NUMBER, PropertyKind::Number),
        is,
        with: Operand::Presence,
    };
    for (test, expected) in [
        (number(Comparison::Not, 1.0), true),
        (number(Comparison::Exactly, 1.0), false),
        (number(Comparison::Below, 1.0), false),
        (number(Comparison::AtLeast, 1.0), false),
        (days_test(Comparison::Not, "today"), true),
        (days_test(Comparison::Before, "today"), false),
        (things(Comparison::NoneOf), true),
        (things(Comparison::Not), true),
        (things(Comparison::AnyOf), false),
        (presence(Comparison::Empty), true),
        (presence(Comparison::Filled), false),
    ] {
        assert_eq!(holds_alone(test.clone(), &empty), expected, "{test:?}");
    }
    // Nobody can be one of none.
    let of_none = Test {
        with: Operand::Things(Things::default()),
        ..things(Comparison::AnyOf)
    };
    assert!(!holds_alone(of_none, &with_number(1.0)));
}

#[test]
fn me_is_whoever_asks() {
    let fact = Fact {
        things: BTreeSet::from([asker().me]),
        ..Fact::default()
    };
    let mine = Facts {
        of: BTreeMap::from([(PEOPLE, fact)]),
        created_by: Some(asker().me),
        ..row()
    };
    for subject in [
        Subject::Property(PEOPLE, PropertyKind::Person),
        Subject::Field(RowField::CreatedBy),
    ] {
        let test = Test {
            subject,
            is: Comparison::Exactly,
            with: Operand::Things(Things {
                ids: BTreeSet::new(),
                me: true,
            }),
        };
        assert!(holds_alone(test.clone(), &mine));
        assert!(!holds_alone(test, &row()));
    }
}

/// The numbers of the tests go on through the groups, in the order in which the database was asked.
#[test]
fn a_text_test_in_a_group_is_judged_by_its_own_number() {
    let text = |is| Test {
        subject: Subject::Field(RowField::Title),
        is,
        with: Operand::Text("seed".to_owned()),
    };
    let setup = Resolved {
        tests: Tests {
            fits: Fits::All,
            tests: vec![text(Comparison::Contains)],
        },
        groups: vec![
            Tests {
                fits: Fits::Any,
                tests: vec![text(Comparison::Contains), text(Comparison::Contains)],
            },
            Tests {
                fits: Fits::All,
                tests: vec![text(Comparison::Lacks)],
            },
        ],
        ..Resolved::default()
    };
    let fits = |hits: &[usize]| {
        let hits = hits.iter().copied().collect();
        asker().fits(&setup, &Facts { hits, ..row() })
    };
    assert!(fits(&[0, 2]));
    assert!(fits(&[0, 1]));
    assert!(!fits(&[0]));
    assert!(!fits(&[1, 2]));
    assert!(!fits(&[0, 1, 3]));
}

/// The rule as a person would say it, with none of the code above.
fn model(fits: Fits, tests: &[(Comparison, f64)], has: Option<f64>) -> bool {
    let holds = |(is, with): &(Comparison, f64)| match (has, is) {
        (None, Comparison::Not) => true,
        (None, _) => false,
        (Some(has), Comparison::Exactly) => has == *with,
        (Some(has), Comparison::Not) => has != *with,
        (Some(has), Comparison::Below) => has < *with,
        (Some(has), Comparison::AtMost) => has <= *with,
        (Some(has), Comparison::Above) => has > *with,
        (Some(has), Comparison::AtLeast) => has >= *with,
        (Some(_), other) => panic!("{other:?} compares no numbers"),
    };
    let kept = tests.iter().filter(|test| holds(test)).count();
    match fits {
        Fits::All => kept == tests.len(),
        Fits::Any => kept > 0 || tests.is_empty(),
    }
}

proptest! {
    #[test]
    fn numbers_are_judged_as_a_person_would(
        tests in prop::collection::vec((0..6_usize, -3..3_i8), 0..5),
        has in prop::option::of(-3..3_i8),
        any in any::<bool>(),
    ) {
        let all = [
            Comparison::Exactly, Comparison::Not, Comparison::Below, Comparison::AtMost,
            Comparison::Above, Comparison::AtLeast,
        ];
        let tests: Vec<_> = tests.into_iter().map(|(is, with)| (all[is], f64::from(with))).collect();
        let fits = if any { Fits::Any } else { Fits::All };
        let has = has.map(f64::from);
        let row = has.map_or_else(row, with_number);
        let asked = tests.iter().map(|(is, with)| number(*is, *with)).collect();
        prop_assert_eq!(asker().fits(&setup(fits, asked), &row), model(fits, &tests, has));
    }
}
