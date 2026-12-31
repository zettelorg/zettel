//! What a page has of a property, as it is compared and stored: one [`Cell`]. From what a request says to a cell, and back
//! to the words of a request. No input and output here: whoever is named by a name is found in `named.rs`.

use std::collections::BTreeSet;

use sqlx::types::Uuid;
use zettel_api::{
    ApiErrorCode, CellNumber, CellText, Day, LinkHref, PropertyKind, PropertyValue, SaidValue,
};

use crate::Refusal;

/// What one page has of one property.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Cell {
    Empty,
    Text(CellText),
    Url(LinkHref),
    Number(CellNumber),
    Ticked,
    /// A day, and the last of several if it is not alone.
    Days(Day, Option<Day>),
    /// An option of a select.
    One(Uuid),
    /// Options, tags, people or pages. Never none.
    Several(BTreeSet<Uuid>),
}

impl Refusal {
    const NO_TEXT: Self = wrong("it takes a text of at most 2,000 characters, or `\"\"` for none");
    const NO_NUMBER: Self = wrong("it takes a number, or `\"\"` for none");
    const NO_TICK: Self = wrong("it takes `true` or `false`");
    const NO_DAYS: Self = wrong(
        "it takes a day such as `\"2026-05-01\"`, days such as `\"2026-05-01/2026-05-03\"`, or `\"\"` for none",
    );
    const NO_ADDRESS: Self =
        wrong("it takes an address such as `\"https://example.org\"`, or `\"\"` for none");
    /// For a select, which has one option at most.
    pub(crate) const ONE_OPTION: Self =
        wrong("it takes one option, by its name or its id, or `\"\"` for none");
    /// For what holds several.
    pub(crate) const NO_NAMES: Self = wrong("it takes names or ids, or `[]` for none");
    /// For a change that adds something to what holds one value.
    pub(crate) const HOLDS_ONE: Self =
        wrong("it holds one value: say all of it in `values`, and nothing in `add` and `remove`");
}

const fn wrong(message: &'static str) -> Refusal {
    Refusal::new(ApiErrorCode::BadRequest, message)
}

/// `2026-05-01`, or `2026-05-01/2026-05-03`.
pub(crate) fn read_days(text: &str) -> Option<(Day, Option<Day>)> {
    let text = text.trim();
    let Some((first, last)) = text.split_once('/') else {
        return Some((Day::read(text)?, None));
    };
    let (first, last) = (Day::read(first)?, Day::read(last)?);
    (first <= last).then(|| (first, (first < last).then_some(last)))
}

/// Whether a property of this kind names things, so that a name in a request has to be looked up.
pub(crate) fn names_things(kind: PropertyKind) -> bool {
    match kind {
        PropertyKind::Select
        | PropertyKind::MultiSelect
        | PropertyKind::Tags
        | PropertyKind::Person
        | PropertyKind::Relation => true,
        PropertyKind::Text
        | PropertyKind::Number
        | PropertyKind::Checkbox
        | PropertyKind::Date
        | PropertyKind::Url => false,
    }
}

impl Cell {
    /// Things as a cell has them.
    pub(crate) fn of_things(things: BTreeSet<Uuid>) -> Self {
        if things.is_empty() {
            Self::Empty
        } else {
            Self::Several(things)
        }
    }

    /// The cell that somebody says, for a kind that names nothing.
    pub(crate) fn read(kind: PropertyKind, said: &SaidValue) -> Result<Self, Refusal> {
        if said.is_none() {
            return Ok(Self::Empty);
        }
        let text = match said {
            SaidValue::Text(text) => Some(text.as_str()),
            SaidValue::Ticked(_) | SaidValue::Number(_) | SaidValue::List(_) => None,
        };
        match kind {
            PropertyKind::Text => {
                let text = text.and_then(|text| CellText::try_from(text.to_owned()).ok());
                text.map(Self::Text).ok_or(Refusal::NO_TEXT)
            }
            PropertyKind::Url => {
                let address = text.and_then(|text| LinkHref::parse(text.trim()).ok());
                address.map(Self::Url).ok_or(Refusal::NO_ADDRESS)
            }
            PropertyKind::Date => {
                let days = text.and_then(read_days);
                let (first, last) = days.ok_or(Refusal::NO_DAYS)?;
                Ok(Self::Days(first, last))
            }
            PropertyKind::Number => match said {
                SaidValue::Number(number) => Ok(Self::Number(*number)),
                SaidValue::Text(_) | SaidValue::Ticked(_) | SaidValue::List(_) => {
                    Err(Refusal::NO_NUMBER)
                }
            },
            PropertyKind::Checkbox => match said {
                SaidValue::Ticked(true) => Ok(Self::Ticked),
                SaidValue::Ticked(false) => Ok(Self::Empty),
                SaidValue::Text(_) | SaidValue::Number(_) | SaidValue::List(_) => {
                    Err(Refusal::NO_TICK)
                }
            },
            PropertyKind::Select => Err(Refusal::ONE_OPTION),
            PropertyKind::MultiSelect
            | PropertyKind::Tags
            | PropertyKind::Person
            | PropertyKind::Relation => Err(Refusal::NO_NAMES),
        }
    }

    /// What a value of an answer is, by the ids in it.
    pub(crate) fn of(value: &PropertyValue) -> Self {
        fn several(ids: impl Iterator<Item = Uuid>) -> Cell {
            Cell::of_things(ids.collect())
        }
        match value {
            PropertyValue::Text { text } => Self::Text(text.clone()),
            PropertyValue::Url { url } => Self::Url(url.clone()),
            PropertyValue::Number { number } => Self::Number(*number),
            PropertyValue::Checkbox { ticked: true } => Self::Ticked,
            PropertyValue::Checkbox { ticked: false } => Self::Empty,
            PropertyValue::Date { day, last_day } => Self::Days(*day, *last_day),
            PropertyValue::Select { option } => Self::One(option.id.0),
            PropertyValue::MultiSelect { options } => several(options.iter().map(|it| it.id.0)),
            PropertyValue::Tags { tags } => several(tags.iter().map(|it| it.id.0)),
            PropertyValue::Person { people } => several(people.iter().map(|it| it.user_id.0)),
            PropertyValue::Relation { pages, .. } => several(pages.iter().map(|it| it.id.0)),
        }
    }

    /// The same in the words of a request, with ids for names.
    pub(crate) fn said(&self) -> SaidValue {
        match self {
            Self::Empty => SaidValue::none(),
            Self::Text(text) => SaidValue::Text(text.as_str().to_owned()),
            Self::Url(url) => SaidValue::Text(url.as_str().to_owned()),
            Self::Number(number) => SaidValue::Number(*number),
            Self::Ticked => SaidValue::Ticked(true),
            Self::Days(day, None) => SaidValue::Text(day.to_string()),
            Self::Days(first, Some(last)) => SaidValue::Text(format!("{first}/{last}")),
            Self::One(id) => SaidValue::Text(id.to_string()),
            Self::Several(ids) => SaidValue::List(ids.iter().map(Uuid::to_string).collect()),
        }
    }

    /// The things in it.
    pub(crate) fn things(&self) -> BTreeSet<Uuid> {
        match self {
            Self::One(id) => BTreeSet::from([*id]),
            Self::Several(ids) => ids.clone(),
            Self::Empty
            | Self::Text(_)
            | Self::Url(_)
            | Self::Number(_)
            | Self::Ticked
            | Self::Days(..) => BTreeSet::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(kind: PropertyKind, said: Value) -> Result<Cell, Refusal> {
        Cell::read(kind, &serde_json::from_value(said).unwrap())
    }

    #[test]
    fn a_value_is_read_by_the_kind_of_its_property_and_said_again() {
        for (kind, said) in [
            (PropertyKind::Text, json!("Ask Ana")),
            (PropertyKind::Text, json!("3")),
            (PropertyKind::Url, json!("https://example.org/")),
            (PropertyKind::Number, json!(2.5)),
            (PropertyKind::Checkbox, json!(true)),
            (PropertyKind::Date, json!("2026-05-01")),
            (PropertyKind::Date, json!("2026-05-01/2026-05-03")),
        ] {
            let cell = read(kind, said.clone()).unwrap();
            assert_eq!(serde_json::to_value(cell.said()).unwrap(), said);
        }
        for kind in [
            PropertyKind::Text,
            PropertyKind::Url,
            PropertyKind::Number,
            PropertyKind::Checkbox,
            PropertyKind::Date,
        ] {
            assert_eq!(read(kind, json!("")), Ok(Cell::Empty), "{kind:?}");
            assert!(read(kind, json!(["Ana"])).is_err(), "{kind:?}");
        }
        assert_eq!(read(PropertyKind::Checkbox, json!(false)), Ok(Cell::Empty));
    }

    #[test]
    fn what_does_not_fit_is_refused_with_what_does() {
        for (kind, wrong) in [
            (PropertyKind::Text, json!(3)),
            (PropertyKind::Text, json!("a".repeat(2001))),
            (PropertyKind::Text, json!("a\u{0}b")),
            (PropertyKind::Url, json!("javascript:alert(1)")),
            (PropertyKind::Number, json!("3")),
            (PropertyKind::Checkbox, json!("yes")),
            (PropertyKind::Date, json!("tomorrow")),
            (PropertyKind::Date, json!("2026-05-03/2026-05-01")),
            (PropertyKind::Date, json!("2026-02-30")),
        ] {
            let refused = read(kind, wrong.clone()).unwrap_err();
            assert!(refused.message.starts_with("it takes"), "{wrong}");
        }
        // One day is a day, however it is said.
        let one = read(PropertyKind::Date, json!("2026-05-01/2026-05-01"));
        assert_eq!(one, read(PropertyKind::Date, json!("2026-05-01")));
    }
}
