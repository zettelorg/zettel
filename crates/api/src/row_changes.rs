//! Making the rows of a database, moving them, and giving several of them their values at once.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::a_few;
use crate::page::{as_page_answer, page_answer};
use crate::place::SaidPlace;
use crate::value::values_body;
use crate::{
    ChangedValues, Icon, ListEnd, NamedValue, NewPlace, Page, PageId, PageTitle, ParentRef,
    SaidValue, SaidValues, ValueEdit, ValuesWere, WrongBody, WrongField,
};

/// A row to make: a page below the database. It is the last one if nothing says where it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewRow {
    /// On one line.
    pub title: PageTitle,
    /// An emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<Icon>,
    /// What it has from the start, by the name of each property or its id: `{"Status": "Doing", "Due": "2026-05-01"}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub values: Option<BTreeMap<String, SaidValue>>,
    /// Among the other rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// Directly before this row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// Directly after this row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
}

/// The same in the one place where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowDraft {
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub place: NewPlace,
    pub values: Vec<ValueEdit>,
}

/// The place in `database` that three fields of a request mean. `None` if they say nothing.
fn place_in(
    database: PageId,
    (position, before_page_id, after_page_id): (Option<ListEnd>, Option<PageId>, Option<PageId>),
) -> Result<Option<NewPlace>, WrongField> {
    let is_said = position.is_some() || before_page_id.is_some() || after_page_id.is_some();
    if !is_said {
        return Ok(None);
    }
    let said = SaidPlace {
        parent_page_id: Some(database),
        space_id: None,
        before_page_id,
        after_page_id,
        position,
    };
    said.read()
}

impl RowDraft {
    /// What a request says about a new row of `database`.
    ///
    /// # Errors
    ///
    /// If it says two places, and as for [`SaidValues::read`](SaidValues::read).
    pub fn read(said: NewRow, database: PageId) -> Result<Self, WrongField> {
        let NewRow {
            title,
            icon,
            values,
            position,
            before_page_id,
            after_page_id,
        } = said;
        let values = SaidValues {
            values,
            ..SaidValues::default()
        };
        let place = place_in(database, (position, before_page_id, after_page_id))?;
        let last = NewPlace::last_in(ParentRef::Page { page_id: database });
        Ok(Self {
            title,
            icon,
            place: place.unwrap_or(last),
            values: values.read()?,
        })
    }
}

values_body! {
    /// A row that is dragged: into another group, to another place there, or both, as one change. What is left out stays.
    pub struct MoveRow {
        /// Among the other rows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub position: Option<ListEnd>,
        /// Directly before this row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub before_page_id: Option<PageId>,
        /// Directly after this row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub after_page_id: Option<PageId>,
    }
}

/// Where a row goes, and what changes about its values. There is always something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowMove {
    pub place: Option<NewPlace>,
    pub values: Vec<ValueEdit>,
}

impl RowMove {
    /// What a request says about a row of `database`.
    ///
    /// # Errors
    ///
    /// If it says nothing, or two places, and as for [`SaidValues::read`](SaidValues::read).
    pub fn read(said: &MoveRow, database: PageId) -> Result<Self, WrongField> {
        let values = said.said_values().read()?;
        let place = (said.position, said.before_page_id, said.after_page_id);
        let place = place_in(database, place)?;
        if values.is_empty() && place.is_none() {
            return Err(WrongField {
                field: "values",
                message: "say what to change, with `values`, or where the row goes, with `after_page_id`, `before_page_id` or \
                          `position`",
            });
        }
        Ok(Self { place, values })
    }
}

/// What a row had and where it stood before it was moved, in the words of a request that moves it. So sent back as it is,
/// it puts the row there again, and is refused if somebody has given it other values since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RowWas {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub values: Option<BTreeMap<String, SaidValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected: Option<BTreeMap<String, SaidValue>>,
    /// The row directly before it, of those that the caller can see. Left out if its place was not changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// `first`, if there was none before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
}

impl RowWas {
    /// `place` is the row that stood before it, if its place was changed at all. `None` if nothing was changed.
    #[must_use]
    pub fn new(values: Option<ValuesWere>, place: Option<Option<PageId>>) -> Option<Self> {
        if values.is_none() && place.is_none() {
            return None;
        }
        let (values, expected) = values.map(|it| (it.values, it.expected)).unzip();
        Some(Self {
            values,
            expected,
            after_page_id: place.flatten(),
            position: (place == Some(None)).then_some(ListEnd::First),
        })
    }
}

page_answer! {
    /// A row by itself: its page, with its values in all columns of the database.
    pub struct RowPage {
        /// In the order of the columns, without those that have none.
        pub values: Vec<NamedValue>,
        /// What the row had and where it stood before. Send it as a request to undo the change. Left out if nothing was
        /// changed, and for a new row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub was: Option<RowWas>,
    }
}

impl RowPage {
    #[must_use]
    pub fn new(page: Page, values: Vec<NamedValue>, was: Option<RowWas>) -> Self {
        as_page_answer!(page; RowPage { values, was })
    }
}

values_body! {
    /// Changes to the values of one row among several.
    pub struct RowValues {
        /// The page of the row.
        pub page_id: PageId,
    }
}

impl RowValues {
    /// What puts back the values that a page had.
    #[must_use]
    pub fn undo(page: PageId, were: ValuesWere) -> Self {
        Self {
            page_id: page,
            values: Some(were.values),
            add: None,
            remove: None,
            expected: Some(were.expected),
        }
    }
}

/// Changes to rows of one database. All of them happen, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangeRows {
    /// 1 to 100, each row once.
    #[serde(deserialize_with = "some_changes")]
    #[schema(min_items = 1, max_items = 100)]
    pub rows: Vec<RowValues>,
}

impl ChangeRows {
    pub const MAX_ROWS: usize = 100;

    /// What changes on each page.
    ///
    /// # Errors
    ///
    /// If a row is there twice or says nothing, for more than 1,000 values, and as for
    /// [`SaidValues::read`](SaidValues::read).
    pub fn read(&self) -> Result<Vec<(PageId, Vec<ValueEdit>)>, WrongBody> {
        let mut seen = BTreeSet::new();
        let mut rows = Vec::with_capacity(self.rows.len());
        for (number, row) in self.rows.iter().enumerate() {
            let wrong = |field, message| WrongBody::Item {
                list: "rows",
                number,
                wrong: WrongField { field, message },
            };
            let edits = row.said_values().read();
            let edits = edits.map_err(|it| wrong(it.field, it.message))?;
            if edits.is_empty() {
                return Err(wrong(
                    "values",
                    "say what to change of this row, or leave it out",
                ));
            }
            if !seen.insert(row.page_id) {
                return Err(wrong(
                    "page_id",
                    "this row is there twice: say all of its changes in one place",
                ));
            }
            rows.push((row.page_id, edits));
        }
        if rows.iter().map(|(_, edits)| edits.len()).sum::<usize>() > 1000 {
            return Err(WrongField {
                field: "rows",
                message: "change at most 1,000 values at once",
            }
            .into());
        }
        Ok(rows)
    }
}

fn some_changes<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<RowValues>, D::Error> {
    a_few(json, 1..=ChangeRows::MAX_ROWS, "rows")
}

/// The values of one of several rows that a request was about, as they are now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedRow {
    /// Of the page.
    pub id: PageId,
    pub values: Vec<NamedValue>,
}

/// Several rows after a change, in the order of the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedRows {
    pub rows: Vec<ChangedRow>,
    /// What the rows had that the change made something else of. Send it as a request to undo the change. Left out if nothing was
    /// changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<ChangeRows>,
}

impl From<Vec<ChangedValues>> for ChangedRows {
    fn from(changed: Vec<ChangedValues>) -> Self {
        let (mut rows, mut were) = (Vec::with_capacity(changed.len()), Vec::new());
        for ChangedValues { id, values, was } in changed {
            rows.push(ChangedRow { id, values });
            were.extend(was.map(|was| RowValues::undo(id, was)));
        }
        let was = (!were.is_empty()).then_some(ChangeRows { rows: were });
        Self { rows, was }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewRow::export_all(config)?;
    MoveRow::export_all(config)?;
    RowPage::export_all(config)?;
    ChangeRows::export_all(config)?;
    ChangedRows::export_all(config)
}

#[cfg(test)]
#[path = "row_changes_tests.rs"]
mod tests;
