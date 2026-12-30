//! Asking for the rows of a database: which of them, in what order, and what comes back.
//!
//! A list that may be empty may be left out, here and in a view: a filter without tests, a row without values.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::lists::{a_few, up_to};
use crate::newtypes::branded;
use crate::text::wire_text;
use crate::{
    CellNumber, CellText, DateRange, Day, NamedEdit, NamedValue, OptionId, PageId, PageNode,
    PageOrder, PageTitle, PropertyId, TagId, Tick, UserId, ValueNow, ViewId, ViewSetup,
};

/// Whether all of some tests have to hold, or any one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Hold {
    All,
    Any,
}

/// Which rows a view shows. Without parts: every row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowFilter {
    pub hold: Hold,
    /// At most 50 tests in all, those in groups counted.
    #[serde(default, deserialize_with = "some_parts")]
    pub parts: Vec<FilterPart>,
}

impl RowFilter {
    pub const MAX_TESTS: usize = 50;

    /// Every row.
    #[must_use]
    pub fn none() -> Self {
        let (hold, parts) = (Hold::All, Vec::new());
        Self { hold, parts }
    }
}

/// A test, or some of them in brackets. There is no group in a group: two levels and no more. A group without
/// tests asks for nothing: it is as if it were not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum FilterPart {
    Test {
        test: RowTest,
    },
    Group {
        hold: Hold,
        #[serde(default, deserialize_with = "some_tests")]
        tests: Vec<RowTest>,
    },
}

fn some_tests<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<RowTest>, D::Error> {
    up_to(json, RowFilter::MAX_TESTS, "tests")
}

fn some_parts<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<FilterPart>, D::Error> {
    use serde::de::Error as _;

    let parts: Vec<FilterPart> = up_to(json, RowFilter::MAX_TESTS, "tests")?;
    let tests = |part: &FilterPart| match part {
        FilterPart::Test { .. } => 1,
        FilterPart::Group { tests, .. } => tests.len(),
    };
    if parts.iter().map(tests).sum::<usize>() > RowFilter::MAX_TESTS {
        return Err(D::Error::custom("at most 50 tests"));
    }
    Ok(parts)
}

/// One sentence about a row. "Is not", "lacks" and "none of" are true for a row without a value. A test has
/// to fit the kind of its property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "test", rename_all = "snake_case")]
pub enum RowTest {
    Title {
        title: TextTest,
    },
    /// Of a text or an address.
    Text {
        property_id: PropertyId,
        text: TextTest,
    },
    Number {
        property_id: PropertyId,
        number: NumberTest,
    },
    Checkbox {
        property_id: PropertyId,
        tick: Tick,
    },
    Days {
        property_id: PropertyId,
        days: DaysTest,
    },
    /// Of a select, of one or of several.
    Option {
        property_id: PropertyId,
        options: OptionAmong,
    },
    Tag {
        tags: TagAmong,
    },
    Person {
        property_id: PropertyId,
        people: PersonAmong,
    },
    /// Of a relation. Pages that the asker cannot open are not there for it.
    Page {
        property_id: PropertyId,
        pages: PageAmong,
    },
    Created {
        within: DateRange,
    },
    Edited {
        within: DateRange,
    },
    CreatedBy {
        people: PersonAmong,
    },
}

/// Texts are compared without regard to case. A letter that Unicode composes of a letter and a mark is compared
/// by the letter: `é` is `e`, and `й` is `и`. `ø`, `ł`, `đ` and `æ` are letters of their own. `empty` and
/// `filled` ask whether there is a text at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum TextTest {
    Contains { text: CellText },
    Lacks { text: CellText },
    Exactly { text: CellText },
    Not { text: CellText },
    Empty,
    Filled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum NumberTest {
    Exactly { number: CellNumber },
    Not { number: CellNumber },
    Below { number: CellNumber },
    AtMost { number: CellNumber },
    Above { number: CellNumber },
    AtLeast { number: CellNumber },
    Empty,
    Filled,
}

/// A span of days is on each of its days, before a day if it ends before it, and after one if it begins after
/// it. `within` means that it touches the days from `from` to `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum DaysTest {
    On { day: DayRef },
    Before { day: DayRef },
    After { day: DayRef },
    Within { from: DayRef, to: DayRef },
    Empty,
    Filled,
}

/// A day, or one that moves with the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "day", rename_all = "snake_case")]
pub enum DayRef {
    On {
        on: Day,
    },
    /// So many days after today; before it, if negative. `0` is today.
    FromToday {
        days: i32,
    },
}

/// A person, or whoever asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "person", rename_all = "snake_case")]
pub enum PersonRef {
    Me,
    User { user_id: UserId },
}

/// Declares "any of", "none of", "empty" and "filled" over one kind of thing: the same four for each, written
/// out because the document has no type with a parameter.
macro_rules! among {
    ($(#[$meta:meta])* $name:ident of $thing:ty) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
        #[serde(tag = "is", rename_all = "snake_case")]
        pub enum $name {
            /// At most 100. Of none, no row passes.
            AnyOf {
                #[serde(default, deserialize_with = "some_of")]
                of: Vec<$thing>,
            },
            /// At most 100. Of none, every row passes.
            NoneOf {
                #[serde(default, deserialize_with = "some_of")]
                of: Vec<$thing>,
            },
            Empty,
            Filled,
        }
    };
}

among! {
    /// Which options a row has.
    OptionAmong of OptionId
}
among! {
    /// Which tags a row has.
    TagAmong of TagId
}
among! {
    /// Which people a row names.
    PersonAmong of PersonRef
}
among! {
    /// Which pages a row names.
    PageAmong of PageId
}

/// How many things one test names at most.
pub const MAX_AMONG: usize = 100;

fn some_of<'de, D, T>(json: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    up_to(json, MAX_AMONG, "of them")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Ascending,
    Descending,
}

/// What rows are ordered by. Not by a person, a relation, tags or several options: those have no order that
/// people agree on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum SortBy {
    Title,
    Created,
    Edited,
    Property { property_id: PropertyId },
}

/// Rows without a value come last, whichever the direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
pub struct RowSort {
    pub by: SortBy,
    pub direction: Direction,
}

wire_text! {
    /// A place in a list of rows. Send back what the answer said, with the same filter, sorts and group: one
    /// from another list is refused. It is still good when its row has gone.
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

/// What a row is put under when rows are in groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "key", rename_all = "snake_case")]
pub enum GroupKey {
    /// The rows without a value.
    Nothing,
    Option {
        option_id: OptionId,
    },
    Person {
        user_id: UserId,
    },
    Tick {
        tick: Tick,
    },
}

/// By what the rows are chosen and ordered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum RowsBy {
    /// The first view of the database, so that the rows can be asked for together with the database itself.
    FirstView,
    View {
        view_id: ViewId,
    },
    /// One that is stored nowhere: what somebody has changed for themselves alone.
    Setup {
        setup: ViewSetup,
    },
}

/// Which day "today" is for whoever asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "today", rename_all = "snake_case")]
pub enum Today {
    /// The day that it is in UTC.
    #[default]
    Utc,
    On {
        day: Day,
    },
}

/// Where a part begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum PartStart {
    First,
    After { after: RowPlace },
}

/// Which of the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "wanted", rename_all = "snake_case")]
pub enum RowsWanted {
    /// The first 100; in groups, 25 of each of the first 50 groups, and of further groups the number alone.
    First,
    /// The next 100.
    After { after: RowPlace },
    /// 25 more of one group.
    InGroup { group: GroupKey, start: PartStart },
    /// Of a calendar: the rows that touch these days, at most 42 days and 1,000 rows.
    Days { from: Day, to: Day },
    /// Those of these that are in the list, at most 100: whoever hears that rows changed asks whether they
    /// still belong.
    Only {
        #[serde(default, deserialize_with = "some_of")]
        page_ids: Vec<PageId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowsRequest {
    pub by: RowsBy,
    pub wanted: RowsWanted,
    /// Left out, it is `utc`.
    #[serde(default, deserialize_with = "left_out")]
    pub today: Today,
}

/// Which rows a part holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "group", rename_all = "snake_case")]
pub enum PartGroup {
    /// The list is not in groups.
    All,
    Of {
        key: GroupKey,
    },
}

/// How many rows a group has that the asker can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "count", rename_all = "snake_case")]
pub enum GroupCount {
    NotCounted,
    Rows { rows: u32 },
}

/// Whether more rows follow those of a part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum PartEnd {
    Last,
    More { after: RowPlace },
}

/// A row: its page, and its values for the columns that the view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Row {
    pub page: PageNode,
    pub values: Vec<NamedValue>,
    /// Where it stands in this order.
    pub place: RowPlace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowsPart {
    pub group: PartGroup,
    pub rows: Vec<Row>,
    pub count: GroupCount,
    pub next: PartEnd,
}

/// Rows of a database that the asker can open, in the order that was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Rows {
    pub parts: Vec<RowsPart>,
}

/// Asks how many rows a view has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CountRequest {
    pub by: RowsBy,
    /// Left out, it is `utc`.
    #[serde(default, deserialize_with = "left_out")]
    pub today: Today,
}

/// How many rows the asker can open. Nobody counts further than 10,000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "count", rename_all = "snake_case")]
pub enum RowCount {
    Exactly { rows: u32 },
    MoreThan { rows: u32 },
}

/// A row to make. It is a page below the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewRow {
    pub title: PageTitle,
    pub order: PageOrder,
    /// What it has from the start, at most 100: for a row that is made in a group or under a filter. Left out,
    /// it has no value.
    #[serde(default, deserialize_with = "some_edits")]
    pub values: Vec<NamedEdit>,
}

/// Where a row goes among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "order", rename_all = "snake_case")]
pub enum RowOrder {
    Keep,
    To { to: PageOrder },
}

/// A row that is dragged: out of one group, into another and to its place there, as one change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowMove {
    /// At most 100.
    #[serde(default, deserialize_with = "some_edits")]
    pub values: Vec<NamedEdit>,
    pub order: RowOrder,
}

/// A change to one value of one row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowEdit {
    pub page_id: PageId,
    pub change: NamedEdit,
}

/// Changes to rows of one database. All of them happen, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowsChange {
    /// 1 to 100.
    #[serde(deserialize_with = "some_changes")]
    pub changes: Vec<RowEdit>,
}

impl RowsChange {
    pub const MAX_CHANGES: usize = 100;
}

fn some_edits<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<NamedEdit>, D::Error> {
    up_to(json, RowsChange::MAX_CHANGES, "values")
}

fn some_changes<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<RowEdit>, D::Error> {
    a_few(json, 1..=RowsChange::MAX_CHANGES, "changes")
}

/// What one cell holds after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedValue {
    pub page_id: PageId,
    pub property_id: PropertyId,
    pub now: ValueNow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedRows {
    /// One for each change, in their order.
    pub values: Vec<ChangedValue>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    RowFilter::export_all(config)?;
    RowSort::export_all(config)?;
    RowPlace::export_all(config)?;
    RowsRequest::export_all(config)?;
    Rows::export_all(config)?;
    CountRequest::export_all(config)?;
    RowCount::export_all(config)?;
    NewRow::export_all(config)?;
    RowMove::export_all(config)?;
    RowsChange::export_all(config)?;
    ChangedRows::export_all(config)
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
