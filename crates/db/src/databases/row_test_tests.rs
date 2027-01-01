use zettel_api::{Direction, ViewLayout};

use super::*;
use crate::databases::Resolved;

fn text(words: &str) -> SaidValue {
    SaidValue::Text(words.to_owned())
}

fn property(kind: PropertyKind) -> Subject {
    Subject::Property(PropertyId::generate(), kind)
}

const COMPARISONS: [Comparison; 15] = [
    Comparison::Exactly,
    Comparison::Not,
    Comparison::Contains,
    Comparison::Lacks,
    Comparison::Below,
    Comparison::AtMost,
    Comparison::Above,
    Comparison::AtLeast,
    Comparison::Before,
    Comparison::After,
    Comparison::Within,
    Comparison::AnyOf,
    Comparison::NoneOf,
    Comparison::Empty,
    Comparison::Filled,
];

/// Every comparison with every kind: what goes together is written down here, and nothing else is let through.
#[test]
fn a_comparison_goes_with_its_kind_and_with_no_other() {
    let one = SaidValue::Number(CellNumber::try_from(1.0).unwrap());
    let list = SaidValue::List(vec!["Doing".to_owned()]);
    let texts = "exactly not contains lacks empty filled";
    let numbers = "exactly not below at_most above at_least empty filled";
    let days = "exactly not before after within empty filled";
    let things = "exactly not any_of none_of empty filled";
    for (kind, value, goes) in [
        (PropertyKind::Text, text("seed"), texts),
        (PropertyKind::Url, text("https"), texts),
        (PropertyKind::Number, one.clone(), numbers),
        (
            PropertyKind::Checkbox,
            SaidValue::Ticked(true),
            "exactly not",
        ),
        (PropertyKind::Date, text("today"), days),
        (PropertyKind::Select, list.clone(), things),
        (PropertyKind::MultiSelect, list.clone(), things),
        (PropertyKind::Tags, list.clone(), things),
        (PropertyKind::Person, list.clone(), things),
        (PropertyKind::Relation, list.clone(), things),
    ] {
        let subject = property(kind);
        for is in COMPARISONS {
            let word = serde_json::to_value(is).unwrap();
            let word = word.as_str().unwrap();
            let is_presence = matches!(is, Comparison::Empty | Comparison::Filled);
            let value = (!is_presence).then_some(&value);
            let is_fine = compared(subject, is, value).is_ok();
            let expected = goes.split(' ').any(|it| it == word);
            assert_eq!(is_fine, expected, "{kind:?} {word}");
        }
        // A value of another kind is refused, whatever the comparison.
        let strange = if kind == PropertyKind::Checkbox {
            &one
        } else {
            &SaidValue::Ticked(true)
        };
        for is in COMPARISONS {
            assert!(compared(subject, is, Some(strange)).is_err(), "{kind:?}");
        }
    }
}

#[test]
fn what_is_compared_with_nothing_has_no_value() {
    let title = Subject::Field(RowField::Title);
    assert!(compared(title, Comparison::Empty, None).is_ok());
    assert!(compared(title, Comparison::Empty, Some(&text("x"))).is_err());
    assert!(compared(title, Comparison::Contains, None).is_err());
    assert!(compared(title, Comparison::Contains, Some(&text(" "))).is_err());
}

#[test]
fn one_day_is_one_and_exactly_means_one_thing() {
    let made = Subject::Field(RowField::CreatedAt);
    let span = text("today-7/today");
    assert!(compared(made, Comparison::Within, Some(&span)).is_ok());
    assert!(compared(made, Comparison::Before, Some(&span)).is_err());
    let two = SaidValue::List(vec!["me".to_owned(), "Ana".to_owned()]);
    let maker = Subject::Field(RowField::CreatedBy);
    assert!(compared(maker, Comparison::AnyOf, Some(&two)).is_ok());
    assert!(compared(maker, Comparison::Exactly, Some(&two)).is_err());
    for none in [SaidValue::List(Vec::new()), text("")] {
        assert!(compared(maker, Comparison::AnyOf, Some(&none)).is_err());
        assert!(compared(maker, Comparison::NoneOf, Some(&none)).is_err());
    }
}

/// What is stored is a request again, so that whoever reads a view can send what they read.
#[test]
fn a_setup_that_was_found_says_itself_in_ids() {
    let (status, option) = (PropertyId::generate(), Uuid::now_v7());
    let resolved = Resolved {
        layout: ViewLayout::Board,
        group_by: Some((status, PropertyKind::Select)),
        tests: Tests {
            fits: Fits::Any,
            tests: vec![
                Test {
                    subject: Subject::Property(status, PropertyKind::Select),
                    is: Comparison::AnyOf,
                    with: Operand::Things(Things {
                        ids: BTreeSet::from([option]),
                        me: true,
                    }),
                },
                Test {
                    subject: Subject::Field(RowField::CreatedAt),
                    is: Comparison::Within,
                    with: Operand::Days(read_span("today-7/today").unwrap()),
                },
            ],
        },
        sorts: vec![(Subject::Field(RowField::Title), Direction::Descending)],
        ..Resolved::default()
    };
    let json = serde_json::to_value(resolved.said()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "layout": "board",
            "group_by": status,
            "fits": "any",
            "filters": [
                { "property": status, "is": "any_of", "value": ["me", option] },
                { "field": "created_at", "is": "within", "value": "today-7/today" },
            ],
            "sorts": [{ "field": "title", "direction": "descending" }],
        })
    );
}
