//! What a page has of a property: its value as an answer says it, and as a request does.
//!
//! An answer has names beside every id, so that a program needs no second question. A request says a value in one plain
//! word, as a person would: `"Doing"`, `3`, `true`, `"2026-05-01"`, `["Ana", "Ben"]`. Which kind of value that is, the kind of the property
//! says. [`SaidValue`] is the one type for it, and what is said there is read by the database, which knows the property.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::value::{F64Deserializer, I64Deserializer, U64Deserializer};
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{ObjectBuilder, Schema, Type};
use utoipa::{PartialSchema, ToSchema};

use crate::line::line_feeds;
use crate::newtypes::{composed, is_forbidden, is_invisible};
use crate::parts::wire_list;
use crate::text::wire_text;
use crate::{
    Day, Icon, LinkHref, PageId, PageTitle, Person, Property, PropertyHome, PropertyId,
    PropertyKind, PropertyName, PropertyOption, PropertyRef, Tag, WrongField,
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
    pub id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub state: RelatedState,
}

/// What a page has of one property. Its `kind` is that of the property. The names of options, people and pages come with
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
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
    /// One that is not ticked has no value.
    Checkbox {
        ticked: bool,
    },
    /// One day, or all days from the first to the last. They have no time and no zone.
    Date {
        day: Day,
        /// `null` for one day alone.
        last_day: Option<Day>,
    },
    Select {
        option: PropertyOption,
    },
    /// In the order of the property.
    MultiSelect {
        options: Vec<PropertyOption>,
    },
    Tags {
        tags: Vec<Tag>,
    },
    Person {
        people: Vec<Person>,
    },
    Relation {
        pages: Vec<RelatedPage>,
        /// Whether it names pages as well that you cannot open. How many is not said.
        has_hidden: bool,
    },
}

/// A value as a request says it. What it means goes by the kind of its property. Of a text, an address and a number: the
/// thing itself. Of a checkbox: `true` or `false`. Of a date: `"2026-05-01"`, or `"2026-05-01/2026-05-03"` for all days from
/// the first to the last. Of a select: the name of an option or its id. Of what holds several, a list or one alone:
/// names or ids of options or tags, people as `me`, by their email address, their whole name or their id, and ids or addresses
/// of pages. `""` says that there is no value.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema, TS)]
#[serde(untagged)]
pub enum SaidValue {
    Ticked(bool),
    Number(CellNumber),
    #[schema(value_type = SaidWord)]
    Text(#[schema(inline)] String),
    #[schema(value_type = Vec<SaidWord>)]
    List(#[schema(inline)] Vec<String>),
}

/// How the document describes a text in a [`SaidValue`]: with the end that [`SaidValue::MAX_CHARS`] gives it.
enum SaidWord {}

impl PartialSchema for SaidWord {
    fn schema() -> RefOr<Schema> {
        let text = ObjectBuilder::new().schema_type(Type::String);
        text.max_length(Some(SaidValue::MAX_CHARS)).into()
    }
}

impl ToSchema for SaidWord {}

/// No number in it is "not a number", which alone is not equal to itself.
impl Eq for SaidValue {}

impl SaidValue {
    /// How many options, tags, people or pages a cell holds at most, and how many one list names.
    pub const MAX_IN_A_CELL: usize = 100;

    /// As long as the longest address.
    const MAX_CHARS: usize = LinkHref::MAX_CHARS;

    /// No value.
    #[must_use]
    pub const fn none() -> Self {
        Self::Text(String::new())
    }

    /// Whether it says that there is no value.
    #[must_use]
    pub fn is_none(&self) -> bool {
        match self {
            Self::Text(text) => text.trim().is_empty(),
            Self::List(list) => list.is_empty(),
            Self::Ticked(_) | Self::Number(_) => false,
        }
    }

    /// All that it names, for a property that holds several.
    #[must_use]
    pub fn listed(&self) -> Option<&[String]> {
        match self {
            Self::Text(_) if self.is_none() => Some(&[]),
            Self::Text(text) => Some(std::slice::from_ref(text)),
            Self::List(list) => Some(list),
            Self::Ticked(_) | Self::Number(_) => None,
        }
    }
}

impl From<PageId> for SaidValue {
    fn from(page: PageId) -> Self {
        Self::Text(page.0.to_string())
    }
}

const WHAT_A_VALUE_IS: &str =
    "a value is a text, a number, `true`, `false` or a list of texts, and `\"\"` for none";

struct ReadValue;

fn fits(text: &str) -> bool {
    text.chars().nth(SaidValue::MAX_CHARS).is_none()
}

impl<'de> Visitor<'de> for ReadValue {
    type Value = SaidValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(WHAT_A_VALUE_IS)
    }

    fn visit_bool<E: Error>(self, ticked: bool) -> Result<SaidValue, E> {
        Ok(SaidValue::Ticked(ticked))
    }

    fn visit_i64<E: Error>(self, number: i64) -> Result<SaidValue, E> {
        CellNumber::deserialize(I64Deserializer::new(number)).map(SaidValue::Number)
    }

    fn visit_u64<E: Error>(self, number: u64) -> Result<SaidValue, E> {
        CellNumber::deserialize(U64Deserializer::new(number)).map(SaidValue::Number)
    }

    fn visit_f64<E: Error>(self, number: f64) -> Result<SaidValue, E> {
        CellNumber::deserialize(F64Deserializer::new(number)).map(SaidValue::Number)
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<SaidValue, E> {
        if fits(text) {
            Ok(SaidValue::Text(text.to_owned()))
        } else {
            Err(E::custom("a value has at most 2048 characters"))
        }
    }

    /// Everywhere else `null` says the same as nothing, so it does not take anything away here either.
    fn visit_unit<E: Error>(self) -> Result<SaidValue, E> {
        Err(E::custom(
            "`null` is no value: say `\"\"` to take the value away, or leave the property out",
        ))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<SaidValue, A::Error> {
        let mut list = Vec::new();
        while let Some(item) = items.next_element::<String>()? {
            if list.len() == SaidValue::MAX_IN_A_CELL || !fits(&item) {
                return Err(A::Error::custom(
                    "a value lists at most 100 things, each in at most 2048 characters",
                ));
            }
            list.push(item);
        }
        Ok(SaidValue::List(list))
    }
}

/// Written out for what it says about a value that is none.
impl<'de> Deserialize<'de> for SaidValue {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        json.deserialize_any(ReadValue)
    }
}

/// What a change does to one value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueChange {
    /// This is the value from then on.
    Set(SaidValue),
    /// Of what holds several: these come to it, and those go. Two people who change the same cell both keep their change.
    Adjust {
        add: Vec<String>,
        remove: Vec<String>,
    },
}

/// One change to what a page has of one property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueEdit {
    pub property: PropertyRef,
    pub change: ValueChange,
    /// What may be replaced. `None`: whatever is there.
    pub expected: Option<SaidValue>,
}

impl ValueEdit {
    /// In which field of a request it is said.
    #[must_use]
    pub fn field(&self) -> &'static str {
        match &self.change {
            ValueChange::Set(_) => "values",
            ValueChange::Adjust { add, .. } if add.is_empty() => "remove",
            ValueChange::Adjust { .. } => "add",
        }
    }
}

/// Values by the names of their properties, or by their ids.
pub(crate) type ValuesByName = BTreeMap<String, SaidValue>;

/// The fields of a request that say something about the values of one page, as they came.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SaidValues {
    pub values: Option<ValuesByName>,
    pub add: Option<ValuesByName>,
    pub remove: Option<ValuesByName>,
    pub expected: Option<ValuesByName>,
}

/// How many values of one page a request changes at most.
const MOST_VALUES: usize = 100;

fn reference(name: &str, field: &'static str) -> Result<PropertyRef, WrongField> {
    let reference = PropertyRef::try_from(name.to_owned()).ok();
    reference.ok_or(WrongField {
        field,
        message: "name each property by its name or its id",
    })
}

fn list(value: Option<&SaidValue>, field: &'static str) -> Result<Vec<String>, WrongField> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let list = value.listed().ok_or(WrongField {
        field,
        message: "only what holds several can be added to or taken from: say names or ids here",
    })?;
    Ok(list.to_vec())
}

impl SaidValues {
    /// Every change that is said, one for each property. None, if nothing is said.
    ///
    /// # Errors
    ///
    /// If a property is said to have a value and to have it changed, if something is expected of one that is not
    /// changed, and for more than 100 properties.
    pub fn read(&self) -> Result<Vec<ValueEdit>, WrongField> {
        let keys = |said: &Option<ValuesByName>| -> BTreeSet<String> {
            said.iter()
                .flatten()
                .map(|(name, _)| name.clone())
                .collect()
        };
        let set = keys(&self.values);
        let adjusted: BTreeSet<String> = &keys(&self.add) | &keys(&self.remove);
        if !set.is_disjoint(&adjusted) {
            return Err(WrongField {
                field: "values",
                message: "say a property in `values`, which is all that it has then, or in `add` and `remove`, and not in both",
            });
        }
        let named = &set | &adjusted;
        if !keys(&self.expected).is_subset(&named) {
            return Err(WrongField {
                field: "expected",
                message: "`expected` says what the changed values may replace: name the same properties there",
            });
        }
        if named.len() > MOST_VALUES {
            return Err(WrongField {
                field: "values",
                message: "change at most 100 properties of a page at once",
            });
        }
        let edits = named.iter().map(|name| self.about(name));
        edits.collect()
    }

    fn about(&self, name: &str) -> Result<ValueEdit, WrongField> {
        let of =
            |said: &'_ Option<ValuesByName>| said.as_ref().and_then(|said| said.get(name).cloned());
        let change = match of(&self.values) {
            Some(value) => ValueChange::Set(value),
            None => ValueChange::Adjust {
                add: list(of(&self.add).as_ref(), "add")?,
                remove: list(of(&self.remove).as_ref(), "remove")?,
            },
        };
        Ok(ValueEdit {
            property: reference(name, "values")?,
            change,
            expected: of(&self.expected),
        })
    }
}

/// Declares the body of a request that changes values of a page: the four fields for that, and whatever else it says.
macro_rules! values_body {
    ($(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS)]
        pub struct $name {
            $($more)*
            /// By the name of each property, or its id: `{"Status": "Doing", "Due": "2026-05-01", "Who": ["me"]}`. `""` takes a value
            /// away. What is left out stays.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub values: Option<std::collections::BTreeMap<String, $crate::SaidValue>>,
            /// What comes to the values of properties that hold several, and leaves the rest as it is.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub add: Option<std::collections::BTreeMap<String, $crate::SaidValue>>,
            /// What goes from them.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub remove: Option<std::collections::BTreeMap<String, $crate::SaidValue>>,
            /// From a `was`: what may be replaced, by the names in `values`. If a property has another value by now, nothing is
            /// changed. Left out, the last change wins.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub expected: Option<std::collections::BTreeMap<String, $crate::SaidValue>>,
        }

        impl $name {
            /// What it says about values.
            #[must_use]
            pub fn said_values(&self) -> $crate::SaidValues {
                $crate::SaidValues {
                    values: self.values.clone(),
                    add: self.add.clone(),
                    remove: self.remove.clone(),
                    expected: self.expected.clone(),
                }
            }
        }
    };
}
pub(crate) use values_body;

values_body! {
    /// Changes to the values of one page: all of them are made, or none.
    pub struct ChangeValues {}
}

impl ChangeValues {
    /// # Errors
    ///
    /// As for [`SaidValues::read`], and if nothing is to change.
    pub fn read(&self) -> Result<Vec<ValueEdit>, WrongField> {
        let edits = self.said_values().read()?;
        if edits.is_empty() {
            return Err(WrongField {
                field: "values",
                message: "say what to change, with `values`, `add` or `remove`",
            });
        }
        Ok(edits)
    }
}

/// What values were before a change, by the ids of their properties, in the words of a request. Beside them is what the
/// change made of them, as what may be replaced. So sent back as it is, it undoes the change, and is refused if somebody
/// has made something else of it since.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ValuesWere {
    pub values: BTreeMap<String, SaidValue>,
    pub expected: BTreeMap<String, SaidValue>,
}

impl ValuesWere {
    /// Notes that `property` had one value and has another one now.
    pub fn note(&mut self, property: PropertyId, was: SaidValue, now: SaidValue) {
        let id = property.0.to_string();
        self.values.insert(id.clone(), was);
        self.expected.insert(id, now);
    }

    /// `None` if nothing was changed.
    #[must_use]
    pub fn if_any(self) -> Option<Self> {
        (!self.values.is_empty()).then_some(self)
    }
}

/// A property with what a page has of it. It has the fields of a [`Property`] itself, so that it is called by
/// its id, as everything is that a list has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageProperty {
    pub id: PropertyId,
    pub name: PropertyName,
    pub kind: PropertyKind,
    /// The options of a select, in their order. Left out for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub options: Option<Vec<PropertyOption>>,
    /// Of a relation: the database whose rows it offers first. Left out if there is none that you can open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub relates_to: Option<PageId>,
    pub home: PropertyHome,
    /// The database that it belongs to, with the `home` `database`. Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub database_id: Option<PageId>,
    /// `null` if the page has none.
    pub value: Option<PropertyValue>,
}

wire_list! {
    /// The properties of a page, with their values.
    PagePropertyList of PageProperty, whole
}

impl PageProperty {
    /// The only way to one: a field that a property gets is missing here until it is passed on.
    #[must_use]
    pub fn of(property: Property, value: Option<PropertyValue>) -> Self {
        let Property {
            id,
            name,
            kind,
            options,
            relates_to,
            home,
            database_id,
        } = property;
        Self {
            id,
            name,
            kind,
            options,
            relates_to,
            home,
            database_id,
            value,
        }
    }
}

/// A value with the name of its property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NamedValue {
    pub property_id: PropertyId,
    pub name: PropertyName,
    /// `null` if there is none.
    pub value: Option<PropertyValue>,
}

/// The values of a page that a request was about, as they are now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedValues {
    /// Of the page.
    pub id: PageId,
    pub values: Vec<NamedValue>,
    /// What they were. Send it as a request to undo the change. Left out if nothing was changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<ValuesWere>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PagePropertyList::export_all(config)?;
    NamedValue::export_all(config)?;
    ChangeValues::export_all(config)?;
    ChangedValues::export_all(config)
}

#[cfg(test)]
#[path = "value_tests.rs"]
mod tests;
