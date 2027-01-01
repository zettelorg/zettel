//! One test of a row, typed by what it is about: a comparison that does not go with the kind of its property is none.

use std::collections::BTreeSet;

use sqlx::types::Uuid;
use zettel_api::{
    CellNumber, Comparison, Fits, PropertyId, PropertyKind, PropertyRef, RowField, RowSubject,
    RowTest, SaidValue,
};

use super::days::{Span, read_span};
use super::setup::wrong;
use crate::Refusal;

impl Refusal {
    const TEXT_TEST: Self = wrong(
        "a text is compared with `contains`, `lacks`, `exactly` or `not` and a text as `value`, or with `empty` or `filled`",
    );
    const NUMBER_TEST: Self = wrong(
        "a number is compared with `exactly`, `not`, `below`, `at_most`, `above` or `at_least` and a number as `value`, or with \
         `empty` or `filled`",
    );
    const TICK_TEST: Self =
        wrong("a checkbox is compared with `exactly` or `not` and `true` or `false` as `value`");
    const DAY_TEST: Self = wrong(
        "days are compared with `exactly`, `not`, `before` or `after` and a day such as `\"2026-05-01\"` or `\"today+7\"`, with \
         `within` and two such as `\"today/today+7\"`, or with `empty` or `filled`",
    );
    const THINGS_TEST: Self = wrong(
        "it is compared with `any_of`, `none_of`, `exactly` or `not` and at least one name or id as `value`, or with `empty` or `filled`",
    );
}

/// What a test or a sort is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subject {
    Field(RowField),
    Property(PropertyId, PropertyKind),
}

impl Subject {
    pub(crate) fn said(self) -> (Option<PropertyRef>, Option<RowField>) {
        match self {
            Self::Field(field) => RowSubject::Field(field),
            Self::Property(id, _) => RowSubject::Property(id.into()),
        }
        .said()
    }
}

/// Things that a row has or has not.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Things {
    pub(crate) ids: BTreeSet<Uuid>,
    /// Among people: whoever asks.
    pub(crate) me: bool,
}

/// What a row is compared with, of the type that its subject has.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    /// Whether there is a value at all.
    Presence,
    Text(String),
    Number(CellNumber),
    Ticked(bool),
    Days(Span),
    Things(Things),
}

/// One test of a row. Its comparison is always one that goes with its operand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Test {
    pub(crate) subject: Subject,
    pub(crate) is: Comparison,
    pub(crate) with: Operand,
}

impl Test {
    pub(super) fn said(&self) -> RowTest {
        let (property, field) = self.subject.said();
        let value = match &self.with {
            Operand::Presence => None,
            Operand::Text(text) => Some(SaidValue::Text(text.clone())),
            Operand::Number(number) => Some(SaidValue::Number(*number)),
            Operand::Ticked(ticked) => Some(SaidValue::Ticked(*ticked)),
            Operand::Days(span) => Some(SaidValue::Text(span.to_string())),
            Operand::Things(things) => {
                let me = things.me.then(|| "me".to_owned());
                let all = me.into_iter().chain(things.ids.iter().map(Uuid::to_string));
                Some(SaidValue::List(all.collect()))
            }
        };
        RowTest {
            property,
            field,
            is: self.is,
            value,
        }
    }
}

/// Tests of which all have to hold, or any.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Tests {
    pub(crate) fits: Fits,
    pub(crate) tests: Vec<Test>,
}

pub(super) fn groups_rows(kind: PropertyKind) -> bool {
    match kind {
        PropertyKind::Select | PropertyKind::Person | PropertyKind::Checkbox => true,
        PropertyKind::Text
        | PropertyKind::Number
        | PropertyKind::Date
        | PropertyKind::MultiSelect
        | PropertyKind::Tags
        | PropertyKind::Relation
        | PropertyKind::Url => false,
    }
}

pub(super) fn is_sorted_by(subject: Subject) -> bool {
    match subject {
        Subject::Field(RowField::Title | RowField::CreatedAt | RowField::UpdatedAt) => true,
        Subject::Field(RowField::CreatedBy) => false,
        Subject::Property(_, kind) => match kind {
            PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Select
            | PropertyKind::Url => true,
            PropertyKind::MultiSelect
            | PropertyKind::Tags
            | PropertyKind::Person
            | PropertyKind::Relation => false,
        },
    }
}

/// What a test compares with, before the names in it are found.
pub(super) enum Compared<'a> {
    With(Operand),
    WithThings(&'a [String]),
}

/// The same for a test that is to be stored, whatever its subject was called.
pub(crate) fn goes_together(subject: Subject, test: &RowTest) -> bool {
    compared(subject, test.is, test.value.as_ref()).is_ok()
}

/// Whether a comparison goes with its subject and with what is said beside it.
pub(super) fn compared(
    subject: Subject,
    is: Comparison,
    value: Option<&SaidValue>,
) -> Result<Compared<'_>, Refusal> {
    let kind = match subject {
        Subject::Property(_, kind) => kind,
        Subject::Field(RowField::Title) => PropertyKind::Text,
        Subject::Field(RowField::CreatedAt | RowField::UpdatedAt) => PropertyKind::Date,
        Subject::Field(RowField::CreatedBy) => PropertyKind::Person,
    };
    let refusal = match kind {
        PropertyKind::Text | PropertyKind::Url => Refusal::TEXT_TEST,
        PropertyKind::Number => Refusal::NUMBER_TEST,
        PropertyKind::Checkbox => Refusal::TICK_TEST,
        PropertyKind::Date => Refusal::DAY_TEST,
        PropertyKind::Select
        | PropertyKind::MultiSelect
        | PropertyKind::Tags
        | PropertyKind::Person
        | PropertyKind::Relation => Refusal::THINGS_TEST,
    };
    let is_presence = matches!(is, Comparison::Empty | Comparison::Filled);
    if is_presence && kind != PropertyKind::Checkbox {
        let is_alone = value.is_none_or(SaidValue::is_none);
        return is_alone
            .then_some(Compared::With(Operand::Presence))
            .ok_or(refusal);
    }
    let value = value.ok_or(refusal)?;
    let with = match (kind, value) {
        (PropertyKind::Text | PropertyKind::Url, SaidValue::Text(text)) => {
            let goes = matches!(
                is,
                Comparison::Contains | Comparison::Lacks | Comparison::Exactly | Comparison::Not
            );
            (goes && !value.is_none()).then(|| Operand::Text(text.trim().to_owned()))
        }
        (PropertyKind::Number, SaidValue::Number(number)) => {
            let goes = matches!(
                is,
                Comparison::Exactly
                    | Comparison::Not
                    | Comparison::Below
                    | Comparison::AtMost
                    | Comparison::Above
                    | Comparison::AtLeast
            );
            goes.then_some(Operand::Number(*number))
        }
        (PropertyKind::Checkbox, SaidValue::Ticked(ticked)) => {
            let goes = matches!(is, Comparison::Exactly | Comparison::Not);
            goes.then_some(Operand::Ticked(*ticked))
        }
        (PropertyKind::Date, SaidValue::Text(text)) => {
            let span = read_span(text).filter(|span| match is {
                Comparison::Exactly | Comparison::Not | Comparison::Before | Comparison::After => {
                    span.is_one_day()
                }
                Comparison::Within => true,
                Comparison::Contains
                | Comparison::Lacks
                | Comparison::Below
                | Comparison::AtMost
                | Comparison::Above
                | Comparison::AtLeast
                | Comparison::AnyOf
                | Comparison::NoneOf
                | Comparison::Empty
                | Comparison::Filled => false,
            });
            span.map(Operand::Days)
        }
        _ => None,
    };
    if let Some(with) = with {
        return Ok(Compared::With(with));
    }
    let names_things = refusal == Refusal::THINGS_TEST;
    let words = value.listed().filter(|words| match is {
        // Nothing is one of none: a test that names nothing is one that somebody has only begun.
        Comparison::AnyOf | Comparison::NoneOf => !words.is_empty(),
        Comparison::Exactly | Comparison::Not => words.len() == 1,
        Comparison::Contains
        | Comparison::Lacks
        | Comparison::Below
        | Comparison::AtMost
        | Comparison::Above
        | Comparison::AtLeast
        | Comparison::Before
        | Comparison::After
        | Comparison::Within
        | Comparison::Empty
        | Comparison::Filled => false,
    });
    words
        .filter(|_| names_things)
        .map(Compared::WithThings)
        .ok_or(refusal)
}

#[cfg(test)]
#[path = "row_test_tests.rs"]
mod tests;
