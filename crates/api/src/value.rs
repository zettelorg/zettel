//! What a page has of a property: its value, and one change to it.
//!
//! Of what a change adds and what it removes, either list may be left out.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::line::line_feeds;
use crate::lists::up_to;
use crate::newtypes::{composed, is_forbidden, is_invisible};
use crate::parts::wire_list;
use crate::text::wire_text;
use crate::{
    Day, Icon, LinkHref, OptionId, PageId, PageTitle, Person, Property, PropertyHome, PropertyId,
    PropertyKind, PropertyName, PropertyOption, Tag, TagId, UserId,
};

wire_text! {
    /// The text in a cell. It may have several lines, each ended by a line feed, however it was sent. White
    /// space around it is removed, so that the first and the last line are never blank. There is no empty one,
    /// and none that shows nothing: a cell without text has no value.
    #[derive(Debug)]
    CellText {
        what: "text of a value",
        rule: "characters",
        format: "cell-text",
        chars: 1..=2000,
        normalize: |raw| composed(&line_feeds(&raw)),
        accept: is_text,
        read: as_str,
        typescript: (type = "string"),
    }
}

/// Line breaks and tabs are text, and no other character that controls something is. Something of it is
/// seen: a text of joiners and other characters that show nothing would be a value that looks like none.
fn is_text(text: &str) -> bool {
    let is_allowed = |c: char| matches!(c, '\n' | '\t') || !is_forbidden(c);
    text.chars().all(is_allowed) && !text.chars().all(is_invisible)
}

/// A number in a cell: a double of 64 bits, neither infinite nor "not a number". So about 15 digits of it
/// count, a whole number is exact up to 2^53, and whatever has more digits is stored as the nearest double.
/// What is stored comes back the same every time.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "f64", into = "f64")]
#[schema(value_type = f64)]
#[ts(type = "number")]
pub struct CellNumber(f64);

/// It is never "not a number", which alone is not equal to itself.
impl Eq for CellNumber {}

/// Why a number was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a number must be finite")]
pub struct NotFinite;

impl TryFrom<f64> for CellNumber {
    type Error = NotFinite;

    fn try_from(number: f64) -> Result<Self, Self::Error> {
        if !number.is_finite() {
            return Err(NotFinite);
        }
        // Zero has one way of being written, so that what is equal is stored alike.
        Ok(Self(if number == 0.0 { 0.0 } else { number }))
    }
}

impl From<CellNumber> for f64 {
    fn from(number: CellNumber) -> Self {
        number.0
    }
}

/// What a checkbox says. One that was never touched has no value, and is shown `unticked`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Tick {
    Ticked,
    Unticked,
}

/// One day, or all days from one to a later one. They have no time and no zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, TS)]
#[serde(tag = "days", rename_all = "snake_case")]
pub enum Days {
    One {
        day: Day,
    },
    /// `last` is after `first`, or it is refused.
    Span {
        first: Day,
        last: Day,
    },
}

/// Written out so that a span that ends before it begins is not read.
impl<'de> Deserialize<'de> for Days {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(tag = "days", rename_all = "snake_case")]
        enum Read {
            One { day: Day },
            Span { first: Day, last: Day },
        }

        match Read::deserialize(json)? {
            Read::One { day } => Ok(Self::One { day }),
            Read::Span { first, last } if last > first => Ok(Self::Span { first, last }),
            Read::Span { .. } => Err(D::Error::custom("last must be a day after first")),
        }
    }
}

/// Whether a page that a relation names is still there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum RelatedState {
    Live,
    Trashed,
}

/// A page that a relation names, and that the reader can open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RelatedPage {
    pub page_id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub state: RelatedState,
}

/// Whether a relation names pages that the reader cannot open. How many is nobody's business.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum OtherPages {
    None,
    Hidden,
}

/// What a page has of one property. The names of options, people and pages come with it, so that a program
/// needs no second question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "value", rename_all = "snake_case")]
pub enum PropertyValue {
    Text {
        text: CellText,
    },
    Url {
        url: LinkHref,
    },
    Number {
        number: CellNumber,
    },
    Checkbox {
        tick: Tick,
    },
    Days {
        days: Days,
    },
    Option {
        option: PropertyOption,
    },
    /// In the order of the property.
    Options {
        options: Vec<PropertyOption>,
    },
    Tags {
        tags: Vec<Tag>,
    },
    People {
        people: Vec<Person>,
    },
    Pages {
        pages: Vec<RelatedPage>,
        others: OtherPages,
    },
}

/// What a cell holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "now", rename_all = "snake_case")]
pub enum ValueNow {
    Empty,
    Value { value: PropertyValue },
}

/// What a text or an address may replace: what the cell held when somebody looked. Whatever a cell can hold
/// of the two can be said here as it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "seen", rename_all = "snake_case")]
pub enum SeenValue {
    /// The last change wins.
    Anything,
    /// The cell had no value.
    Empty,
    /// The cell of a text held this. That of an address never does.
    Text { text: CellText },
    /// The cell of an address held this. That of a text never does.
    Url { url: LinkHref },
}

/// One change to what a page has of a property. Each of them can be sent twice and is the same as once.
/// It has to fit the kind of the property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum ValueEdit {
    /// If the cell holds something else than `expected` by now, and not this text either, nothing is changed
    /// and the answer is `value_changed`.
    SetText {
        text: CellText,
        expected: SeenValue,
    },
    /// As for a text.
    SetUrl {
        url: LinkHref,
        expected: SeenValue,
    },
    SetNumber {
        number: CellNumber,
    },
    SetTick {
        tick: Tick,
    },
    SetDays {
        days: Days,
    },
    SetOption {
        option_id: OptionId,
    },
    /// Only what was added and what was removed is said, so that two people who change the same cell both
    /// keep their change. At most 100 of each, here and below.
    ChangeOptions {
        #[serde(default, deserialize_with = "some_of")]
        add: Vec<OptionId>,
        #[serde(default, deserialize_with = "some_of")]
        remove: Vec<OptionId>,
    },
    ChangeTags {
        #[serde(default, deserialize_with = "some_of")]
        add: Vec<TagId>,
        #[serde(default, deserialize_with = "some_of")]
        remove: Vec<TagId>,
    },
    ChangePeople {
        #[serde(default, deserialize_with = "some_of")]
        add: Vec<UserId>,
        #[serde(default, deserialize_with = "some_of")]
        remove: Vec<UserId>,
    },
    ChangePages {
        #[serde(default, deserialize_with = "some_of")]
        add: Vec<PageId>,
        #[serde(default, deserialize_with = "some_of")]
        remove: Vec<PageId>,
    },
    /// Takes the value away. Pages of a relation that the caller cannot open stay.
    Clear,
}

impl ValueEdit {
    /// How many options, tags, people or pages a cell holds at most, and how many one change names.
    pub const MAX_IN_A_CELL: usize = 100;
}

fn some_of<'de, D, T>(json: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    up_to(json, ValueEdit::MAX_IN_A_CELL, "of them")
}

/// A property with what a page has of it. It has the fields of a [`Property`] itself, so that it is called by
/// its id, as everything is that a list has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageProperty {
    pub id: PropertyId,
    pub name: PropertyName,
    pub kind: PropertyKind,
    pub home: PropertyHome,
    pub now: ValueNow,
}

wire_list! {
    /// The properties of a page, with their values.
    PagePropertyList of PageProperty, whole
}

impl PageProperty {
    /// The only way to one: a field that a property gets is missing here until it is passed on.
    #[must_use]
    pub fn of(property: Property, now: ValueNow) -> Self {
        let Property {
            id,
            name,
            kind,
            home,
        } = property;
        Self {
            id,
            name,
            kind,
            home,
            now,
        }
    }
}

/// A value by the id of its property, where the properties are known already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NamedValue {
    pub property_id: PropertyId,
    pub value: PropertyValue,
}

/// A change to the value of one property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NamedEdit {
    pub property_id: PropertyId,
    pub edit: ValueEdit,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PagePropertyList::export_all(config)?;
    NamedValue::export_all(config)?;
    NamedEdit::export_all(config)?;
    ValueEdit::export_all(config)?;
    ValueNow::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_number_comes_back_as_it_was_sent() {
        // A sample of all bit patterns, spread by a multiplier that visits every one of them in the end.
        let mut bits: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..20_000 {
            bits = bits.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let Ok(number) = CellNumber::try_from(f64::from_bits(bits)) else {
                continue;
            };
            let sent = serde_json::to_string(&number).unwrap();
            let read: CellNumber = serde_json::from_str(&sent).unwrap();
            assert_eq!(
                f64::from(read).to_bits(),
                f64::from(number).to_bits(),
                "{sent}"
            );
        }
    }

    #[test]
    fn what_json_cannot_say_is_no_number() {
        for wrong in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(CellNumber::try_from(wrong), Err(NotFinite));
        }
        assert!(serde_json::from_value::<CellNumber>(json!("1")).is_err());
        let zero = CellNumber::try_from(-0.0).unwrap();
        assert_eq!(serde_json::to_string(&zero).unwrap(), "0.0");
    }

    #[test]
    fn a_text_has_lines_and_no_empty_one() {
        assert!(CellText::try_from("one\n\ttwo".to_owned()).is_ok());
        assert!(CellText::try_from(String::new()).is_err());
        assert!(CellText::try_from("a\u{0}b".to_owned()).is_err());
        assert!(CellText::try_from("a".repeat(2001)).is_err());
    }

    /// What was written on Windows, or pasted from there, ends its lines with two characters.
    #[test]
    fn a_line_ends_however_it_was_written() {
        let text = CellText::try_from("one\r\ntwo\rthree\n".to_owned()).unwrap();
        assert_eq!(text.as_str(), "one\ntwo\nthree");
    }

    /// A cell with a text shows something: "is not empty" would find one that looks empty otherwise.
    #[test]
    fn a_text_shows_something() {
        for unseen in ["\u{200b}", "\u{200b}\n\u{feff}", "\u{2060}\t\u{ad}"] {
            assert!(CellText::try_from(unseen.to_owned()).is_err(), "{unseen:?}");
        }
        // Beside something that is seen they are part of the text, as a joiner in an emoji is.
        assert!(CellText::try_from("a\u{200d}b".to_owned()).is_ok());
        // A mark by itself is seen.
        assert!(CellText::try_from("\u{301}".to_owned()).is_ok());
    }

    #[test]
    fn white_space_around_a_text_is_removed() {
        let text = CellText::try_from(" \n one\n\ttwo \n".to_owned()).unwrap();
        assert_eq!(text.as_str(), "one\n\ttwo");
        assert!(CellText::try_from(" \n".to_owned()).is_err());
    }

    /// An address is kept as it was sent, and may be longer than a text.
    #[test]
    fn whatever_a_cell_holds_can_be_said_as_what_was_seen() {
        let long = format!("https://example.org/{}", "a".repeat(2028));
        // Not composed: a text would be another one.
        let apart = "https://example.org/e\u{301}";
        for address in [long.as_str(), apart] {
            let held = PropertyValue::Url {
                url: LinkHref::parse(address).unwrap(),
            };
            let held = serde_json::to_value(held).unwrap();
            let seen = json!({ "seen": "url", "url": held["url"] });
            let read: SeenValue = serde_json::from_value(seen).unwrap();
            let SeenValue::Url { url } = read else {
                panic!("not an address: {read:?}");
            };
            assert_eq!(url.as_str(), address);
        }
        let held = PropertyValue::Text {
            text: CellText::try_from("a".repeat(2000)).unwrap(),
        };
        let held = serde_json::to_value(held).unwrap();
        let seen = json!({ "seen": "text", "text": held["text"] });
        assert!(serde_json::from_value::<SeenValue>(seen).is_ok());
    }

    #[test]
    fn a_span_ends_after_it_begins() {
        let span =
            |first: &str, last: &str| json!({ "days": "span", "first": first, "last": last });
        assert!(serde_json::from_value::<Days>(span("2026-05-01", "2026-05-02")).is_ok());
        for (first, last) in [("2026-05-01", "2026-05-01"), ("2026-05-02", "2026-05-01")] {
            assert!(serde_json::from_value::<Days>(span(first, last)).is_err());
        }
    }

    #[test]
    fn an_edit_is_written_as_it_is_read() {
        let page = PageId::generate();
        let edits = [
            json!({ "edit": "set_text", "text": "Seeds", "expected": { "seen": "empty" } }),
            json!({ "edit": "set_url", "url": "https://example.org/", "expected": { "seen": "url", "url": "https://example.org/old" } }),
            json!({ "edit": "set_number", "number": 2.5 }),
            json!({ "edit": "set_tick", "tick": "ticked" }),
            json!({ "edit": "set_days", "days": { "days": "span", "first": "2026-05-01", "last": "2026-05-03" } }),
            json!({ "edit": "change_pages", "add": [page], "remove": [] }),
            json!({ "edit": "clear" }),
        ];
        for edit in edits {
            let read: ValueEdit = serde_json::from_value(edit.clone()).unwrap();
            assert_eq!(serde_json::to_value(read).unwrap(), edit);
        }
    }

    #[test]
    fn one_change_names_a_hundred_things_and_no_more() {
        let many: Vec<_> = (0..=ValueEdit::MAX_IN_A_CELL)
            .map(|_| PageId::generate())
            .collect();
        let edit = json!({ "edit": "change_pages", "add": many, "remove": [] });
        let refused = serde_json::from_value::<ValueEdit>(edit).unwrap_err();
        assert!(refused.to_string().contains("at most 100"), "{refused}");
    }
}
