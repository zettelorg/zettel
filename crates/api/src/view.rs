//! The views of a database: a table, a board or a calendar over the same rows.
//!
//! A list that may be empty may be left out: a view without sorts shows the rows in the order made by hand.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::a_few;
use crate::newtypes::wire_name;
use crate::{GroupKey, PropertyId, RowFilter, RowSort, ViewId, ViewVersion};

wire_name! {
    /// What a view is called: a single line. White space around it is removed.
    ViewName, "view", max = 100
}

/// How wide a column is, in pixels: 40 to 2,000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "u16", into = "u16")]
#[schema(value_type = u16, minimum = 40, maximum = 2000)]
#[ts(type = "number")]
pub struct Pixels(u16);

/// Why a width was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a width must be 40 to 2000 pixels")]
pub struct WrongWidth;

impl TryFrom<u16> for Pixels {
    type Error = WrongWidth;

    fn try_from(pixels: u16) -> Result<Self, Self::Error> {
        if (40..=2000).contains(&pixels) {
            Ok(Self(pixels))
        } else {
            Err(WrongWidth)
        }
    }
}

impl From<Pixels> for u16 {
    fn from(pixels: Pixels) -> Self {
        pixels.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "width", rename_all = "snake_case")]
pub enum ColumnWidth {
    /// As wide as its kind usually is.
    Usual,
    Set {
        pixels: Pixels,
    },
}

/// A column that a view shows. A view shows them in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
pub struct ShownColumn {
    pub property_id: PropertyId,
    pub width: ColumnWidth,
}

/// Whether the rows of a table are under headings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "group", rename_all = "snake_case")]
pub enum TableGroup {
    None,
    /// By a select, a person or a checkbox.
    By {
        property_id: PropertyId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "layout", rename_all = "snake_case")]
pub enum ViewLayout {
    Table {
        group: TableGroup,
    },
    /// A column of cards for each option, person, or yes and no.
    Board {
        property_id: PropertyId,
        /// The columns that are folded away, at most 100.
        #[serde(default, deserialize_with = "some_keys")]
        folded: Vec<GroupKey>,
    },
    /// By a date.
    Calendar {
        property_id: PropertyId,
    },
}

/// What a view shows and how. It names properties and options by id. One that is gone, or that the reader
/// does not know, is left out when it is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ViewSetup {
    pub layout: ViewLayout,
    pub filter: RowFilter,
    /// At most 3. Without one, the rows are in the order that people gave them by hand.
    #[serde(default, deserialize_with = "some_sorts")]
    pub sorts: Vec<RowSort>,
    /// At most 100.
    #[serde(default, deserialize_with = "some_columns")]
    pub shown: Vec<ShownColumn>,
}

impl ViewSetup {
    pub const MAX_SORTS: usize = 3;
    pub const MAX_COLUMNS: usize = 100;

    /// A table of all rows, without columns.
    #[must_use]
    pub fn table() -> Self {
        Self {
            layout: ViewLayout::Table {
                group: TableGroup::None,
            },
            filter: RowFilter::none(),
            sorts: Vec::new(),
            shown: Vec::new(),
        }
    }
}

fn some_keys<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<GroupKey>, D::Error> {
    a_few(json, 0..=ViewSetup::MAX_COLUMNS, "folded columns")
}

fn some_sorts<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<RowSort>, D::Error> {
    a_few(json, 0..=ViewSetup::MAX_SORTS, "sorts")
}

fn some_columns<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<ShownColumn>, D::Error> {
    a_few(json, 0..=ViewSetup::MAX_COLUMNS, "columns")
}

/// Whether a setup is all that is stored. `in_part`: it names something that the reader does not know, which
/// was left out. Such a view cannot be saved over, only saved as a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SetupSeen {
    Whole,
    InPart,
}

/// A view of a database, for everybody who can open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct View {
    pub id: ViewId,
    pub name: ViewName,
    pub setup: ViewSetup,
    /// Another one after each change of the setup.
    pub version: ViewVersion,
    pub seen: SetupSeen,
}

/// Where a view goes among the tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum ViewPlace {
    First,
    Last,
    After { view_id: ViewId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewView {
    pub name: ViewName,
    pub setup: ViewSetup,
    pub to: ViewPlace,
}

/// One change to a view, for everybody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum ViewEdit {
    Rename {
        name: ViewName,
    },
    /// If the view has another version than `seen` by now, nothing is changed, and the answer is `conflict`.
    SetSetup {
        setup: ViewSetup,
        seen: ViewVersion,
    },
    Move {
        to: ViewPlace,
    },
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    View::export_all(config)?;
    NewView::export_all(config)?;
    ViewEdit::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_setup_is_written_as_it_is_read() {
        let property = PropertyId::generate();
        let setup = json!({
            "layout": { "layout": "board", "property_id": property, "folded": [{ "key": "nothing" }] },
            "filter": { "hold": "all", "parts": [] },
            "sorts": [{ "by": { "by": "title" }, "direction": "descending" }],
            "shown": [{ "property_id": property, "width": { "width": "set", "pixels": 240 } }],
        });
        let read: ViewSetup = serde_json::from_value(setup.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), setup);
        let table = serde_json::to_value(ViewSetup::table()).unwrap();
        assert_eq!(
            table["layout"],
            json!({ "layout": "table", "group": { "group": "none" } })
        );
    }

    #[test]
    fn a_view_has_three_sorts_and_no_more() {
        let sort = json!({ "by": { "by": "created" }, "direction": "ascending" });
        let mut setup = serde_json::to_value(ViewSetup::table()).unwrap();
        setup["sorts"] = json!([sort, sort, sort, sort]);
        let refused = serde_json::from_value::<ViewSetup>(setup).unwrap_err();
        assert!(refused.to_string().contains("at most 3 sorts"), "{refused}");
    }

    #[test]
    fn a_column_is_neither_a_line_nor_the_whole_screen() {
        for wrong in [0, 39, 2001] {
            assert_eq!(Pixels::try_from(wrong), Err(WrongWidth));
        }
        assert_eq!(u16::from(Pixels::try_from(40).unwrap()), 40);
    }
}
