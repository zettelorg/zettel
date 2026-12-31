//! Asking for the rows of a database: which of them, in what order, and what comes back.
//!
//! What a row has to fit is a list of tests, and beside it a list of groups of tests: two levels and no more. The same
//! fields say it in a view and in a search (`view.rs`).

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::blocks::small_number;
use crate::lists::{a_few, a_few_if_any};
use crate::newtypes::branded;
use crate::parts::wire_list;
use crate::setup::rows_body;
use crate::text::wire_text;
use crate::tree::{as_page_line, page_line};
use crate::{
    ChangeRows, Day, ListEnd, NamedValue, PageId, PageNode, PropertyOrNone, PropertyRef, SaidValue,
    ViewId, WrongField,
};

/// Whether a row has to fit all of some tests, or any one of them.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum Fits {
    #[default]
    All,
    Any,
}

/// What every row has beside its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum RowField {
    Title,
    CreatedAt,
    UpdatedAt,
    /// Nothing is sorted by it.
    CreatedBy,
}

/// How a value is compared. `not`, `lacks` and `none_of` are true for a row without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    /// Of a text: it is this one. Of days: it is on this day. Of what holds several: it has this one.
    Exactly,
    Not,
    /// Of a text. Case and accents make no difference.
    Contains,
    Lacks,
    /// Of a number.
    Below,
    AtMost,
    Above,
    AtLeast,
    /// Of days: they end before this day.
    Before,
    /// They begin after this day.
    After,
    /// They touch the days from one to another: `"2026-05-01/2026-05-31"`.
    Within,
    /// Of options, tags, people and pages: one of these at least.
    AnyOf,
    NoneOf,
    /// There is no value, and the test has none either.
    Empty,
    Filled,
}

/// One sentence about a row, such as `{"property": "Status", "is": "any_of", "value": ["Doing"]}`,
/// `{"property": "Due", "is": "before", "value": "today+7"}` or `{"field": "title", "is": "contains", "value": "seed"}`. It has
/// to fit the kind of its property. A day can be one that moves with the calendar: `today`, `today+7` and `today-7`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowTest {
    /// A column of the database, by its name or its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub property: Option<PropertyRef>,
    /// Instead of a property: something that every row has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub field: Option<RowField>,
    pub is: Comparison,
    /// What it is compared with, said as a value is. `me` is whoever asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub value: Option<SaidValue>,
}

/// Some tests in brackets. Without a test it asks for nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct FilterGroup {
    /// `all` by default.
    #[serde(default, deserialize_with = "crate::body::left_out")]
    pub fits: Fits,
    #[serde(deserialize_with = "some_tests")]
    #[schema(max_items = 50)]
    pub filters: Vec<RowTest>,
}

/// How many tests a view or a search has at most, those in groups counted.
pub const MAX_FILTERS: usize = 50;

fn some_tests<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<RowTest>, D::Error> {
    a_few(json, 0..=MAX_FILTERS, "filters")
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Ascending,
    Descending,
}

/// What rows are ordered by: `{"property": "Due"}` or `{"field": "title", "direction": "descending"}`. Rows without a
/// value come last, whichever the direction. Options are in the order of their property. Not by people, a relation, tags or
/// several options: those have no order that people agree on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowSort {
    /// A column of the database, by its name or its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub property: Option<PropertyRef>,
    /// Instead of a property: something that every row has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub field: Option<RowField>,
    /// `ascending` by default.
    #[serde(default, deserialize_with = "crate::body::left_out")]
    pub direction: Direction,
}

/// What a test or a sort is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowSubject {
    Property(PropertyRef),
    Field(RowField),
}

impl RowSubject {
    /// `None` if both are said, or neither.
    #[must_use]
    pub fn read(property: Option<&PropertyRef>, field: Option<RowField>) -> Option<Self> {
        match (property, field) {
            (Some(property), None) => Some(Self::Property(property.clone())),
            (None, Some(field)) => Some(Self::Field(field)),
            (Some(_), Some(_)) | (None, None) => None,
        }
    }

    /// The two fields that say it.
    #[must_use]
    pub fn said(self) -> (Option<PropertyRef>, Option<RowField>) {
        match self {
            Self::Property(property) => (Some(property), None),
            Self::Field(field) => (None, Some(field)),
        }
    }
}

wire_text! {
    /// A place in a list of rows: send back what `next` says, with the same search. One from another
    /// list is refused. It is still good when its row has gone.
    #[derive(Debug)]
    RowPlace {
        what: "a place among rows",
        rule: "letters, digits, - and _",
        format: "row-place",
        chars: 1..=2000,
        normalize: |raw| raw,
        accept: is_place,
        read: as_str,
        typescript: (as = "<Self as crate::newtypes::Branded>::Brand"),
    }
}

branded!(RowPlace);

fn is_place(text: &str) -> bool {
    let is_digit = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    text.bytes().all(is_digit)
}

/// What a [`GroupKey`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowGroup {
    /// The rows without a value.
    None,
    /// The option or the person with this id: the property by which rows are in groups says which of the two.
    Thing(Uuid),
    Ticked,
    Unticked,
}

/// What a row is put under when rows are in groups: the id of an option or of a person, `true` or `false` for a checkbox,
/// and `none` for the rows without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, min_length = 4, max_length = 36, format = "row-group")]
#[ts(type = "string")]
pub struct GroupKey(RowGroup);

impl RowGroup {
    /// What a row has that is under it and under nothing else, in the words of a request.
    #[must_use]
    pub fn value(self) -> SaidValue {
        match self {
            Self::None => SaidValue::none(),
            Self::Thing(id) => SaidValue::Text(id.to_string()),
            Self::Ticked => SaidValue::Ticked(true),
            Self::Unticked => SaidValue::Ticked(false),
        }
    }
}

/// Why a text is no [`GroupKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a group is the id of an option or of a person, `true`, `false` or `none`")]
pub struct NoGroup;

impl GroupKey {
    #[must_use]
    pub const fn group(self) -> RowGroup {
        self.0
    }
}

impl From<RowGroup> for GroupKey {
    fn from(group: RowGroup) -> Self {
        Self(group)
    }
}

impl TryFrom<String> for GroupKey {
    type Error = NoGroup;

    fn try_from(text: String) -> Result<Self, NoGroup> {
        Ok(Self(match text.as_str() {
            "none" => RowGroup::None,
            "true" => RowGroup::Ticked,
            "false" => RowGroup::Unticked,
            id => RowGroup::Thing(crate::IdText::Id.read(id).ok_or(NoGroup)?),
        }))
    }
}

impl From<GroupKey> for String {
    fn from(GroupKey(group): GroupKey) -> Self {
        match group {
            RowGroup::None => "none".to_owned(),
            RowGroup::Ticked => "true".to_owned(),
            RowGroup::Unticked => "false".to_owned(),
            RowGroup::Thing(id) => id.to_string(),
        }
    }
}

small_number! {
    /// How many rows somebody gets at once.
    RowLimit(u16, "u16"), "the limit of a list of rows", 1..=1000
}

rows_body! {
    /// Which rows of a database, and in what order. Without any of it: all rows, in the order that people gave them by hand.
    /// With `view_id` it is what that view shows, and whatever else is said here stands in place of what the view says.
    /// With `from` or `to` the rows are in no groups.
    pub struct SearchRows {
        /// One of the views in `get_database`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub view_id: Option<ViewId>,
        /// Which day `today` is for whoever asks. Left out, it is the day in UTC.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub today: Option<Day>,
        /// Only the rows of this group, as the `groups` of an answer name it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub group: Option<GroupKey>,
        /// Only rows whose `date_property` touches this day or a later one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub from: Option<Day>,
        /// Only rows whose `date_property` touches this day or an earlier one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub to: Option<Day>,
        /// Only these rows, as far as the list has them, each with where it stands: `after_page_id`, the row right before it, or
        /// `position` for the first. In groups that is within its group, and `count` and `groups` say how many there are now of
        /// all rows. For whoever hears that some have changed. It goes with neither `after` nor `limit`.
        #[serde(
            default,
            deserialize_with = "some_rows",
            skip_serializing_if = "Option::is_none"
        )]
        #[schema(nullable = false, max_items = 100)]
        #[ts(optional)]
        pub page_ids: Option<Vec<PageId>>,
        /// The `next` of the answer before, or of one of its groups together with that `group`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub after: Option<RowPlace>,
        /// 1 to 1000 rows; 100 by default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub limit: Option<RowLimit>,
        /// The values to have of each row, in this order, by the names of the columns. Left out, all that the view shows.
        #[serde(default, deserialize_with = "crate::setup::some_columns", skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false, max_items = 100)]
        #[ts(optional)]
        pub columns: Option<Vec<PropertyRef>>,
    }
}

fn some_rows<'de, D: Deserializer<'de>>(json: D) -> Result<Option<Vec<PageId>>, D::Error> {
    a_few_if_any(json, 0..=ChangeRows::MAX_ROWS, "rows")
}

/// The days that a calendar shows: from the first to the last, of which one may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownDays {
    pub from: Option<Day>,
    pub to: Option<Day>,
}

impl SearchRows {
    /// The days that it asks for. `None` if it asks for no days.
    ///
    /// # Errors
    ///
    /// If they end before they begin, and for what does nothing beside something else that is said.
    pub fn days(&self) -> Result<Option<ShownDays>, WrongField> {
        let wrong = |field, message| Err(WrongField { field, message });
        if self.page_ids.is_some() && self.after.is_some() {
            return wrong(
                "after",
                "`page_ids` gives all of these rows at once: leave `after` out",
            );
        }
        if self.page_ids.is_some() && self.limit.is_some() {
            return wrong(
                "limit",
                "`page_ids` gives all of these rows at once: leave `limit` out",
            );
        }
        let is_grouped = |by: &PropertyOrNone| by.property().is_some();
        if (self.from.is_some() || self.to.is_some())
            && (self.group.is_some() || self.group_by.as_ref().is_some_and(is_grouped))
        {
            return wrong(
                "from",
                "the rows of some days are in no groups: leave out `from` and `to`, or `group` and `group_by`",
            );
        }
        let (from, to) = (self.from, self.to);
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err(WrongField {
                field: "from",
                message: "`from` is after `to`: no day is between them",
            });
        }
        let is_said = from.is_some() || to.is_some();
        Ok(is_said.then_some(ShownDays { from, to }))
    }
}

page_line! {
    /// A row: its page, and its values in the columns that were asked for.
    pub struct Row {
        /// In the order of the columns, without those that have none.
        pub values: Vec<NamedValue>,
        /// The group that it is under here. A row with two people is under each of them. Left out if the rows are in no groups.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub group: Option<GroupKey>,
        /// The row right before it in the list, or in its group. Only for `page_ids`, and left out for the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub after_page_id: Option<PageId>,
        /// `first`, if none is before it. Only for `page_ids`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub position: Option<ListEnd>,
    }
}

/// Where a row is in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowStands {
    pub group: Option<GroupKey>,
    /// The row before it, for whoever has asked where it is. `Some(None)`: there is none.
    pub after: Option<Option<PageId>>,
}

impl Row {
    #[must_use]
    pub fn new(page: PageNode, values: Vec<NamedValue>, stands: RowStands) -> Self {
        let RowStands { group, after } = stands;
        let position = (after == Some(None)).then_some(ListEnd::First);
        let after_page_id = after.flatten();
        as_page_line!(PageNode {} = page; Row { values, group, after_page_id, position })
    }
}

/// The rows of one option, of one person, or that are ticked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowsGroup {
    pub group: GroupKey,
    /// What a row has of the property when it is in this group: the value to send with `move_row` for a row that is dragged here.
    pub value: SaidValue,
    /// What the option or the person is called. `null` for a checkbox and for the rows without a value.
    pub name: Option<String>,
    /// How many rows it has that you can open.
    pub count: u32,
    /// Where the group goes on: send it as `after`, together with this `group`. `null` if all of its rows are here, and for a
    /// group after the first 40 with rows, of which none are: ask for that `group` alone. Always `null` for `page_ids`.
    pub next: Option<RowPlace>,
}

wire_list! {
    /// Rows of a database that the reader can open, in the order that was asked for. In groups, the first 25 of each of the
    /// first 40 groups, one group after the other.
    RowList of Row, after RowPlace, at most 1000, else 100, {
        /// How many rows there are in all, of those that the reader can open.
        count: u32,
        /// Every group, also one without a row. Left out if the rows are in no groups, or if one group was asked for.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        groups: Vec<RowsGroup>,
    }
}

impl RowList {
    /// How many rows of each group come together with the others.
    pub const OF_EACH_GROUP: usize = 25;
    /// Of how many groups they come.
    pub const GROUPS_WITH_ROWS: usize = 40;
}

const _: () = assert!(RowLimit::MAX.get() == <RowList as crate::InParts>::MOST);

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SearchRows::export_all(config)?;
    RowList::export_all(config)?;
    RowPlace::export_all(config)
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
