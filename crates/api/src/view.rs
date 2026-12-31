//! The views of a database: a table, a board or a calendar over the same rows.
//!
//! What a view shows is said in the same plain fields wherever somebody says it: for a new view, for a change of one, and in
//! a search for rows (`setup_body!`). [`SaidSetup`] is what they say together. [`ViewSetup`] is the whole of it, as it
//! is stored: everything in it is there, and names each property by its id.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::{a_few_if_any, up_to};
use crate::newtypes::wire_name;
use crate::property::ListPlace;
use crate::rows::MAX_FILTERS;
use crate::{
    FilterGroup, Fits, GroupKey, ListEnd, PropertyId, PropertyRef, RowSort, RowTest, ViewId,
    ViewVersion, WrongField,
};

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

/// A column that a view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ShownColumn {
    /// By its name or its id.
    pub property: PropertyRef,
    /// Left out, it is as wide as its kind usually is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub width: Option<Pixels>,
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

/// A property by its name or its id, or `""` for none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, max_length = 100, format = "property-or-none")]
#[ts(type = "string")]
pub struct PropertyOrNone(Option<PropertyRef>);

impl PropertyOrNone {
    #[must_use]
    pub fn property(&self) -> Option<&PropertyRef> {
        self.0.as_ref()
    }
}

impl TryFrom<String> for PropertyOrNone {
    type Error = crate::NameError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let property = (!text.is_empty()).then(|| PropertyRef::try_from(text));
        property.transpose().map(Self)
    }
}

impl From<PropertyOrNone> for String {
    fn from(property: PropertyOrNone) -> Self {
        property.0.map(Self::from).unwrap_or_default()
    }
}

/// What a request says about the setup of a view. What is `None` was left out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaidSetup {
    pub layout: Option<ViewLayout>,
    pub group_by: Option<PropertyOrNone>,
    pub date_property: Option<PropertyOrNone>,
    pub fits: Option<Fits>,
    pub filters: Option<Vec<RowTest>>,
    pub filter_groups: Option<Vec<FilterGroup>>,
    pub sorts: Option<Vec<RowSort>>,
    pub columns: Option<Vec<ShownColumn>>,
    pub folded: Option<Vec<GroupKey>>,
}

impl SaidSetup {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Declares the body of a request that says what a view shows, or some of it, beside whatever else it says.
macro_rules! setup_body {
    ($(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $crate::view::setup_body! { derive(Default) $(#[$about])* pub struct $name { $($more)* } }
    };
    (derive($($default:ident)?) $(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq, $($default,)? serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS)]
        pub struct $name {
            $($more)*
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub layout: Option<$crate::ViewLayout>,
            /// A select, a person or a checkbox, by which the rows are in groups; `""` for none.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub group_by: Option<$crate::PropertyOrNone>,
            /// The date by which a calendar shows the rows; `""` for none.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub date_property: Option<$crate::PropertyOrNone>,
            /// Whether a row has to fit all of `filters` and `filter_groups`, or any one of them. `all` by default.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub fits: Option<$crate::Fits>,
            /// What a row has to fit. At most 50 tests, those in groups counted.
            #[serde(default, deserialize_with = "crate::view::some_filters", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 50)]
            #[ts(optional)]
            pub filters: Option<Vec<$crate::RowTest>>,
            /// Tests in brackets, each group as one more test.
            #[serde(default, deserialize_with = "crate::view::some_groups", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 50)]
            #[ts(optional)]
            pub filter_groups: Option<Vec<$crate::FilterGroup>>,
            /// At most 3. Without one, the rows are in the order that people gave them by hand.
            #[serde(default, deserialize_with = "crate::view::some_sorts", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 3)]
            #[ts(optional)]
            pub sorts: Option<Vec<$crate::RowSort>>,
            /// The columns to show, in this order. Without one, all columns of the database.
            #[serde(default, deserialize_with = "crate::view::some_columns", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 100)]
            #[ts(optional)]
            pub columns: Option<Vec<$crate::ShownColumn>>,
            /// The groups that are folded away.
            #[serde(default, deserialize_with = "crate::view::some_keys", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 100)]
            #[ts(optional)]
            pub folded: Option<Vec<$crate::GroupKey>>,
        }

        impl $name {
            /// What it says about the setup of a view.
            #[must_use]
            pub fn said_setup(&self) -> $crate::SaidSetup {
                $crate::SaidSetup {
                    layout: self.layout,
                    group_by: self.group_by.clone(),
                    date_property: self.date_property.clone(),
                    fits: self.fits,
                    filters: self.filters.clone(),
                    filter_groups: self.filter_groups.clone(),
                    sorts: self.sorts.clone(),
                    columns: self.columns.clone(),
                    folded: self.folded.clone(),
                }
            }
        }
    };
}
pub(crate) use setup_body;

pub(crate) fn some_filters<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<RowTest>>, D::Error> {
    a_few_if_any(json, 0..=MAX_FILTERS, "filters")
}

pub(crate) fn some_groups<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<FilterGroup>>, D::Error> {
    a_few_if_any(json, 0..=MAX_FILTERS, "groups of filters")
}

pub(crate) fn some_sorts<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<RowSort>>, D::Error> {
    a_few_if_any(json, 0..=ViewSetup::MAX_SORTS, "sorts")
}

pub(crate) fn some_columns<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<ShownColumn>>, D::Error> {
    a_few_if_any(json, 0..=ViewSetup::MAX_COLUMNS, "columns")
}

pub(crate) fn some_keys<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<GroupKey>>, D::Error> {
    a_few_if_any(json, 0..=ViewSetup::MAX_COLUMNS, "folded groups")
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
    pub columns: Vec<ShownColumn>,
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

/// A view of a database, for everybody who can open it. It names properties and options by their ids. What it names and is gone
/// is left out. What it says about rows is what `search_rows` takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct View {
    pub id: ViewId,
    pub name: ViewName,
    pub layout: ViewLayout,
    /// `null` if the rows are in no groups.
    pub group_by: Option<PropertyId>,
    pub date_property: Option<PropertyId>,
    pub fits: Fits,
    pub filters: Vec<RowTest>,
    pub filter_groups: Vec<FilterGroup>,
    pub sorts: Vec<RowSort>,
    /// Empty: all columns of the database.
    pub columns: Vec<ShownColumn>,
    pub folded: Vec<GroupKey>,
    /// Another one after each change.
    pub version: ViewVersion,
    /// Whether its filters name something that you cannot see, which is left out here. Then only somebody who sees it can change
    /// them.
    pub in_part: bool,
}

/// A view to make. It is the last one if nothing says where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewSeen {
    pub version: ViewVersion,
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
            columns,
            folded,
        } = setup;
        let ViewSeen { version, in_part } = seen;
        Self {
            id,
            name,
            layout,
            group_by,
            date_property,
            fits,
            filters,
            filter_groups,
            sorts,
            columns,
            folded,
            version,
            in_part,
        }
    }
}

setup_body! {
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

setup_body! {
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
    /// request to undo the change. Its place is not in it. Left out if nothing else was changed.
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
            "columns": [{ "property": "Who", "width": 240 }],
            "folded": ["none"],
        });
        let view: NewView = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(view.place(), Ok(ListPlace::Last));
        let setup = view.said_setup();
        assert_eq!(setup.layout, Some(ViewLayout::Board));
        assert_eq!((setup.fits, setup.date_property), (None, None));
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

    #[test]
    fn a_column_is_neither_a_line_nor_the_whole_screen() {
        for wrong in [0, 39, 2001] {
            assert_eq!(Pixels::try_from(wrong), Err(WrongWidth));
        }
        assert_eq!(u16::from(Pixels::try_from(40).unwrap()), 40);
    }
}
