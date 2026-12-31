//! The views of a database: a table, a board or a calendar over the same rows.
//!
//! What a view shows is said in the same plain fields wherever somebody says it: for a new view, for a change of one, and in
//! a search for rows (`setup.rs`). [`SaidSetup`](crate::SaidSetup) is what they say together. [`ViewSetup`] is the whole of it, as it
//! is stored: everything in it is there, and names each property by its id.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::up_to;
use crate::newtypes::wire_name;
use crate::property::ListPlace;
use crate::setup::view_body;
use crate::{
    ColumnWidth, FilterGroup, Fits, GroupKey, ListEnd, PropertyId, PropertyRef, RowSort, RowTest,
    ViewId, ViewVersion, WrongField,
};

wire_name! {
    /// What a view is called: a single line. White space around it is removed.
    ViewName, "view", max = 100
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ViewLayout {
    #[default]
    Table,
    /// A column of cards for each option, person, or yes and no: by `group_by`.
    Board,
    /// By `date_property`.
    Calendar,
}

fn stored_keys<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<GroupKey>, D::Error> {
    up_to(json, ViewSetup::MAX_COLUMNS, "folded groups")
}

/// What a view shows and how, as it is stored: with the ids of properties, options and people.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ViewSetup {
    #[serde(default)]
    pub layout: ViewLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<PropertyId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_property: Option<PropertyId>,
    #[serde(default)]
    pub fits: Fits,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<RowTest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filter_groups: Vec<FilterGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sorts: Vec<RowSort>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub column_order: Vec<PropertyRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<PropertyRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widths: Vec<ColumnWidth>,
    #[serde(
        default,
        deserialize_with = "stored_keys",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub folded: Vec<GroupKey>,
}

impl ViewSetup {
    pub const MAX_SORTS: usize = 3;
    pub const MAX_COLUMNS: usize = 100;

    /// How many tests there are, those in groups counted.
    #[must_use]
    pub fn tests(&self) -> usize {
        let inside = self.filter_groups.iter().map(|group| group.filters.len());
        self.filters.len() + inside.sum::<usize>()
    }
}

/// What a view cannot do without, and what is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum MissingInView {
    /// It is a board, and the property by which its rows were in groups was deleted.
    GroupBy,
    /// It is a calendar, and the date by which it showed the rows was deleted.
    DateProperty,
}

/// A view of a database, for everybody who can open it. It names properties and options by their ids. What it names and is gone
/// is left out, and is there again when somebody brings it back. What it says about rows is what `search_rows` takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct View {
    pub id: ViewId,
    pub name: ViewName,
    /// `table` as well for a board or a calendar of which something is `missing`.
    pub layout: ViewLayout,
    /// What such a view had. It is what it was as soon as that is brought back, or is said anew. Left out if nothing is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub missing: Option<MissingInView>,
    /// `null` if the rows are in no groups. A calendar shows none, and keeps it for when it is a board again.
    pub group_by: Option<PropertyId>,
    pub date_property: Option<PropertyId>,
    pub fits: Fits,
    pub filters: Vec<RowTest>,
    pub filter_groups: Vec<FilterGroup>,
    pub sorts: Vec<RowSort>,
    /// The columns that come first, in this order. All others come after them as the database has them.
    pub column_order: Vec<PropertyRef>,
    pub hidden: Vec<PropertyRef>,
    /// Of the title too. Any other column is as wide as its kind usually is.
    pub widths: Vec<ColumnWidth>,
    pub folded: Vec<GroupKey>,
    /// Another one after each change, but for one of its place.
    pub version: ViewVersion,
    /// Whether its filters name something that you cannot see, which is left out here. Then only somebody who sees it can change
    /// them.
    pub in_part: bool,
}

/// What a view has beside its setup, for one reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewSeen {
    pub version: ViewVersion,
    pub missing: Option<MissingInView>,
    pub in_part: bool,
}

impl View {
    #[must_use]
    pub fn new(id: ViewId, name: ViewName, setup: ViewSetup, seen: ViewSeen) -> Self {
        let ViewSetup {
            layout,
            group_by,
            date_property,
            fits,
            filters,
            filter_groups,
            sorts,
            column_order,
            hidden,
            widths,
            folded,
        } = setup;
        let ViewSeen {
            version,
            missing,
            in_part,
        } = seen;
        Self {
            id,
            name,
            layout,
            missing,
            group_by,
            date_property,
            fits,
            filters,
            filter_groups,
            sorts,
            column_order,
            hidden,
            widths,
            folded,
            version,
            in_part,
        }
    }
}

view_body! {
    derive()
    /// A view to make. It is the last one if nothing says where it goes.
    pub struct NewView {
        pub name: ViewName,
        /// Among the other views.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub position: Option<ListEnd>,
        /// Directly after this view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub after_view_id: Option<ViewId>,
    }
}

impl NewView {
    /// # Errors
    ///
    /// If it says two places.
    pub fn place(&self) -> Result<ListPlace<ViewId>, WrongField> {
        let place = ListPlace::read(self.position, self.after_view_id)?;
        Ok(place.unwrap_or(ListPlace::Last))
    }
}

view_body! {
    derive(Default)
    /// Changes of a view, for everybody: all of them, or none. What is left out stays, and what is said stands in place of all
    /// that was there: `filters` are all filters.
    pub struct ChangeView {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub name: Option<ViewName>,
        /// Among the other views.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub position: Option<ListEnd>,
        /// Directly after this view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub after_view_id: Option<ViewId>,
        /// The `version` that was read. If the view has another one by now, nothing is changed (`value_changed`). Left out, the
        /// last change wins.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub expected_version: Option<ViewVersion>,
    }
}

impl ChangeView {
    /// Where it goes, if it goes anywhere.
    ///
    /// # Errors
    ///
    /// If it says two places, or nothing at all is to change.
    pub fn place(&self) -> Result<Option<ListPlace<ViewId>>, WrongField> {
        let place = ListPlace::read(self.position, self.after_view_id)?;
        if self.name.is_none() && place.is_none() && self.said_setup().is_empty() {
            return Err(WrongField {
                field: "name",
                message: "say what to change, such as `name`, `filters` or `sorts`",
            });
        }
        Ok(place)
    }
}

/// A view after a change, and what the change replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedView {
    pub view: View,
    /// What was there before, of what the change made another one, with the version that the view has now. Send it as a
    /// request to undo the change. Its place is in it if the change moved it. Left out if nothing was changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<ChangeView>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    View::export_all(config)?;
    NewView::export_all(config)?;
    ChangeView::export_all(config)?;
    ChangedView::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_view_is_said_in_plain_fields() {
        let body = json!({
            "name": "By status",
            "layout": "board",
            "group_by": "Status",
            "filters": [{ "property": "Due", "is": "before", "value": "today" }],
            "sorts": [{ "property": "Due", "direction": "descending" }],
            "column_order": ["Who"],
            "hidden": ["Due"],
            "widths": [{ "property": "Who", "width": 240 }, { "field": "title", "width": 320 }],
            "folded": ["none"],
        });
        let view: NewView = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(view.place(), Ok(ListPlace::Last));
        let setup = view.said_setup();
        assert_eq!(setup.layout, Some(ViewLayout::Board));
        assert_eq!((setup.rows.fits, setup.rows.date_property), (None, None));
        assert_eq!(serde_json::to_value(view).unwrap(), body);
    }

    #[test]
    fn a_change_says_something_and_one_place() {
        let read = |body| serde_json::from_value::<ChangeView>(body).unwrap().place();
        assert_eq!(read(json!({ "sorts": [] })), Ok(None));
        assert_eq!(
            read(json!({ "position": "first" })),
            Ok(Some(ListPlace::First))
        );
        let version = ViewVersion::generate();
        for (wrong, field) in [
            (json!({}), "name"),
            (json!({ "expected_version": version }), "name"),
            (
                json!({ "position": "first", "after_view_id": ViewId::generate() }),
                "position",
            ),
        ] {
            assert_eq!(read(wrong).unwrap_err().field, field);
        }
    }

    #[test]
    fn a_setup_is_stored_as_it_is_read_and_a_table_is_nothing() {
        assert_eq!(
            serde_json::to_value(ViewSetup::default()).unwrap(),
            json!({ "layout": "table", "fits": "all" })
        );
        let stored = json!({
            "layout": "board",
            "group_by": PropertyId::generate(),
            "fits": "any",
            "filters": [{ "field": "title", "is": "filled" }],
            "filter_groups": [{ "fits": "all", "filters": [{ "field": "title", "is": "filled" }] }],
            "folded": ["none"],
        });
        let read: ViewSetup = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(read.tests(), 2);
        assert_eq!(serde_json::to_value(read).unwrap(), stored);
    }

    #[test]
    fn a_view_has_three_sorts_and_no_more() {
        let sorts = json!({ "sorts": vec![json!({ "field": "title" }); 4] });
        let refused = serde_json::from_value::<ChangeView>(sorts).unwrap_err();
        assert!(refused.to_string().contains("at most 3 sorts"), "{refused}");
    }
}
