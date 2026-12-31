//! What somebody says about the rows of a database that they want, and how a view shows them: the same plain fields
//! wherever it is said, in a search for rows and in a view.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::a_few_if_any;
use crate::rows::MAX_FILTERS;
use crate::{
    FilterGroup, Fits, GroupKey, PropertyRef, RowField, RowSort, RowTest, ViewLayout, ViewSetup,
};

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

/// How wide a view shows one column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ColumnWidth {
    /// A column of the database, by its name or its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub property: Option<PropertyRef>,
    /// Instead of a property: `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub field: Option<RowField>,
    pub width: Pixels,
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

/// What a request says about which rows there are and in what order. What is `None` was left out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaidRows {
    pub group_by: Option<PropertyOrNone>,
    pub date_property: Option<PropertyOrNone>,
    pub fits: Option<Fits>,
    pub filters: Option<Vec<RowTest>>,
    pub filter_groups: Option<Vec<FilterGroup>>,
    pub sorts: Option<Vec<RowSort>>,
}

/// What a request says about the setup of a view: which rows it has, and how it shows them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaidSetup {
    pub rows: SaidRows,
    pub layout: Option<ViewLayout>,
    pub column_order: Option<Vec<PropertyRef>>,
    pub hidden: Option<Vec<PropertyRef>>,
    pub widths: Option<Vec<ColumnWidth>>,
    pub folded: Option<Vec<GroupKey>>,
}

impl SaidSetup {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Declares the body of a request that says which rows it is about, or some of that, beside whatever else it says.
macro_rules! rows_body {
    ($(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $crate::setup::rows_body! { derive(Default) $(#[$about])* pub struct $name { $($more)* } }
    };
    (derive($($default:ident)?) $(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq, $($default,)? serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS)]
        pub struct $name {
            $($more)*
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
            #[serde(default, deserialize_with = "crate::setup::some_filters", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 50)]
            #[ts(optional)]
            pub filters: Option<Vec<$crate::RowTest>>,
            /// Tests in brackets, each group as one more test.
            #[serde(default, deserialize_with = "crate::setup::some_groups", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 50)]
            #[ts(optional)]
            pub filter_groups: Option<Vec<$crate::FilterGroup>>,
            /// At most 3. Without one, the rows are in the order that people gave them by hand.
            #[serde(default, deserialize_with = "crate::setup::some_sorts", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 3)]
            #[ts(optional)]
            pub sorts: Option<Vec<$crate::RowSort>>,
        }

        impl $name {
            /// What it says about which rows there are.
            #[must_use]
            pub fn said_rows(&self) -> $crate::SaidRows {
                $crate::SaidRows {
                    group_by: self.group_by.clone(),
                    date_property: self.date_property.clone(),
                    fits: self.fits,
                    filters: self.filters.clone(),
                    filter_groups: self.filter_groups.clone(),
                    sorts: self.sorts.clone(),
                }
            }
        }
    };
}
pub(crate) use rows_body;

/// The same for a view, which also says how it shows them.
macro_rules! view_body {
    (derive($($default:ident)?) $(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $crate::setup::rows_body! {
            derive($($default)?)
            $(#[$about])*
            pub struct $name {
            $($more)*
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false)]
            #[ts(optional)]
            pub layout: Option<$crate::ViewLayout>,
            /// The columns that come first, in this order. All others come after them as the database has them, also a new one.
            #[serde(default, deserialize_with = "crate::setup::some_columns", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 100)]
            #[ts(optional)]
            pub column_order: Option<Vec<$crate::PropertyRef>>,
            /// The columns that are not shown.
            #[serde(default, deserialize_with = "crate::setup::some_columns", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 100)]
            #[ts(optional)]
            pub hidden: Option<Vec<$crate::PropertyRef>>,
            /// Of the columns and of the title: `[{"field": "title", "width": 320}]`. Any other is as wide as its kind usually is.
            #[serde(default, deserialize_with = "crate::setup::some_widths", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 101)]
            #[ts(optional)]
            pub widths: Option<Vec<$crate::ColumnWidth>>,
            /// The groups that are folded away.
            #[serde(default, deserialize_with = "crate::setup::some_keys", skip_serializing_if = "Option::is_none")]
            #[schema(nullable = false, max_items = 100)]
            #[ts(optional)]
            pub folded: Option<Vec<$crate::GroupKey>>,
            }
        }

        impl $name {
            /// What it says about the setup of a view.
            #[must_use]
            pub fn said_setup(&self) -> $crate::SaidSetup {
                $crate::SaidSetup {
                    rows: self.said_rows(),
                    layout: self.layout,
                    column_order: self.column_order.clone(),
                    hidden: self.hidden.clone(),
                    widths: self.widths.clone(),
                    folded: self.folded.clone(),
                }
            }
        }
    };
}
pub(crate) use view_body;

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
) -> Result<Option<Vec<PropertyRef>>, D::Error> {
    a_few_if_any(json, 0..=ViewSetup::MAX_COLUMNS, "columns")
}

pub(crate) fn some_widths<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<ColumnWidth>>, D::Error> {
    // And the title.
    a_few_if_any(json, 0..=ViewSetup::MAX_COLUMNS + 1, "widths")
}

pub(crate) fn some_keys<'de, D: Deserializer<'de>>(
    json: D,
) -> Result<Option<Vec<GroupKey>>, D::Error> {
    a_few_if_any(json, 0..=ViewSetup::MAX_COLUMNS, "folded groups")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_neither_a_line_nor_the_whole_screen() {
        for wrong in [0, 39, 2001] {
            assert_eq!(Pixels::try_from(wrong), Err(WrongWidth));
        }
        assert_eq!(u16::from(Pixels::try_from(40).unwrap()), 40);
    }
}
