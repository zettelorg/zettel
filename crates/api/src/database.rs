//! A database: a page whose subpages are its rows, with columns and views.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::page::{as_page_answer, page_answer};
use crate::property::{ListPlace, some_options};
use crate::{
    DeletedProperty, Icon, ListEnd, NewPlace, NewProperty, NewPropertyKind, OptionName, Page,
    PageId, PageTitle, Property, PropertyDraft, PropertyId, PropertyName, PropertyRef, SaidPlace,
    SpaceId, View, WrongBody, WrongField,
};

/// What kind of page a page is. A row is a page like any other: its parent, a database, says that it is one.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    #[default]
    Page,
    /// Its subpages are its rows. The tree does not list them.
    Database,
}

impl PageKind {
    #[must_use]
    pub const fn new(is_database: bool) -> Self {
        if is_database {
            Self::Database
        } else {
            Self::Page
        }
    }
}

page_answer! {
    /// A database: its page, and what it is made of, as far as the reader knows it. Its rows are asked for by themselves, with
    /// `search_rows`.
    pub struct Database {
        /// In their order, at most 100.
        pub columns: Vec<Property>,
        /// In their order, at most 50. A database always has one.
        pub views: Vec<View>,
        /// The columns that were deleted in the last 30 days. Only for somebody who can bring them back.
        pub deleted: Vec<DeletedProperty>,
    }
}

/// What a database is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseParts {
    pub columns: Vec<Property>,
    pub views: Vec<View>,
    pub deleted: Vec<DeletedProperty>,
}

impl Database {
    pub const MAX_COLUMNS: usize = 100;
    pub const MAX_VIEWS: usize = 50;

    #[must_use]
    pub fn new(page: Page, parts: DatabaseParts) -> Self {
        let DatabaseParts {
            columns,
            views,
            deleted,
        } = parts;
        as_page_answer!(page; Database { columns, views, deleted })
    }
}

/// A database to make. Where it goes is said as for a page, with `parent_page_id`, `space_id`, `before_page_id` or
/// `after_page_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewDatabase {
    /// On one line.
    pub title: PageTitle,
    /// Its columns, in their order, beside the title that every row has.
    #[serde(
        default,
        deserialize_with = "some_columns",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, max_items = 100)]
    #[ts(optional)]
    pub columns: Option<Vec<NewProperty>>,
    /// Into this page: its id or address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// At the top of this space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// Directly before this page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// Directly after this page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// `last` by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// An emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<Icon>,
}

fn some_columns<'de, D: Deserializer<'de>>(json: D) -> Result<Option<Vec<NewProperty>>, D::Error> {
    crate::lists::a_few_if_any(json, 0..=Database::MAX_COLUMNS, "columns")
}

/// A database to make, in the one place where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseDraft {
    pub place: NewPlace,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub columns: Vec<PropertyDraft>,
}

impl TryFrom<NewDatabase> for DatabaseDraft {
    type Error = WrongBody;

    fn try_from(said: NewDatabase) -> Result<Self, WrongBody> {
        let NewDatabase {
            title,
            columns,
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            icon,
        } = said;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        let columns = columns.unwrap_or_default().into_iter().enumerate();
        let columns = columns.map(|(number, column)| {
            PropertyDraft::try_from(column).map_err(|wrong| WrongBody::Item {
                list: "columns",
                number,
                wrong,
            })
        });
        Ok(Self {
            place: place.read_one()?,
            title,
            icon,
            columns: columns.collect::<Result<_, _>>()?,
        })
    }
}

/// A column for a database: a new property of its own with a `name` and a `kind`, or with `property` one that the workspace has
/// already, such as the tags. It is the last one if nothing says where it goes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct NewColumn {
    /// Of a new property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<PropertyName>,
    /// Of a new property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub kind: Option<NewPropertyKind>,
    /// The names of the options of a `select` or a `multi_select`, in their order.
    #[serde(
        default,
        deserialize_with = "some_options",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, max_items = 100)]
    #[ts(optional)]
    pub options: Option<Vec<OptionName>>,
    /// Of a `relation`: the database whose rows it offers first. Any page can be chosen all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub relates_to: Option<PageId>,
    /// Instead of a new one: a property of the workspace, by its name or its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub property: Option<PropertyRef>,
    /// Among the other columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// Directly after the column of this property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_property_id: Option<PropertyId>,
}

/// What becomes a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnDraft {
    /// A property of its own, which only this database has.
    New(PropertyDraft),
    /// A property of the workspace.
    Existing(PropertyRef),
}

/// The same with where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnAndPlace {
    pub column: ColumnDraft,
    pub place: ListPlace<PropertyId>,
}

impl TryFrom<NewColumn> for ColumnAndPlace {
    type Error = WrongField;

    fn try_from(said: NewColumn) -> Result<Self, WrongField> {
        let NewColumn {
            name,
            kind,
            options,
            relates_to,
            property,
            position,
            after_property_id,
        } = said;
        let place = ListPlace::read(position, after_property_id)?.unwrap_or(ListPlace::Last);
        let column = match (property, name, kind) {
            (Some(property), None, None) if options.is_none() && relates_to.is_none() => {
                ColumnDraft::Existing(property)
            }
            (Some(_), _, _) => {
                return Err(WrongField {
                    field: "property",
                    message: "`property` is one that the workspace has: leave it out for a new one, and `name`, `kind`, \
                              `options` and `relates_to` out for that one",
                });
            }
            (None, Some(name), Some(kind)) => {
                let new = NewProperty {
                    name,
                    kind,
                    options,
                    relates_to,
                };
                ColumnDraft::New(new.try_into()?)
            }
            (None, None, _) => {
                return Err(WrongField {
                    field: "name",
                    message: "say `name` and `kind` for a new column, or `property` for a property of the workspace",
                });
            }
            (None, Some(_), None) => {
                return Err(WrongField {
                    field: "kind",
                    message: "say with `kind` what the new column holds, such as `text` or `select`",
                });
            }
        };
        Ok(Self { column, place })
    }
}

/// Where a column goes: to one end, or directly after another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct MoveColumn {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// Directly after the column of this property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_property_id: Option<PropertyId>,
}

impl TryFrom<MoveColumn> for ListPlace<PropertyId> {
    type Error = WrongField;

    fn try_from(said: MoveColumn) -> Result<Self, WrongField> {
        let place = Self::read(said.position, said.after_property_id)?;
        place.ok_or(WrongField {
            field: "after_property_id",
            message: "say where the column goes, with `after_property_id` or `position`",
        })
    }
}

page_answer! {
    /// A database after a column of it was moved.
    pub struct MovedColumn {
        pub columns: Vec<Property>,
        pub views: Vec<View>,
        /// As in `get_database`.
        pub deleted: Vec<DeletedProperty>,
        /// Where the column stood. Send it as a request to undo the change. Left out if it stands where it stood.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        pub was: Option<MoveColumn>,
    }
}

impl MovedColumn {
    #[must_use]
    pub fn new(page: Page, parts: DatabaseParts, was: Option<ListPlace<PropertyId>>) -> Self {
        let DatabaseParts {
            columns,
            views,
            deleted,
        } = parts;
        let was = was.map(|place| {
            let (position, after_property_id) = ListPlace::said(Some(place));
            MoveColumn {
                position,
                after_property_id,
            }
        });
        as_page_answer!(page; MovedColumn { columns, views, deleted, was })
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PageKind::export_all(config)?;
    Database::export_all(config)?;
    NewDatabase::export_all(config)?;
    NewColumn::export_all(config)?;
    MoveColumn::export_all(config)?;
    MovedColumn::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn column(body: Value) -> Result<ColumnAndPlace, WrongField> {
        serde_json::from_value::<NewColumn>(body)
            .unwrap()
            .try_into()
    }

    #[test]
    fn a_column_is_new_or_of_the_workspace() {
        let property = PropertyId::generate();
        let new = json!({ "name": "Due", "kind": "date", "after_property_id": property });
        let new = column(new).unwrap();
        assert!(matches!(new.column, ColumnDraft::New(_)));
        assert_eq!(new.place, ListPlace::After(property));
        let tags = column(json!({ "property": "Tags" })).unwrap();
        assert!(matches!(tags.column, ColumnDraft::Existing(_)));
        assert_eq!(tags.place, ListPlace::Last);
        for (wrong, field) in [
            (json!({}), "name"),
            (json!({ "kind": "date" }), "name"),
            (json!({ "name": "Due" }), "kind"),
            (json!({ "name": "Due", "property": "Due" }), "property"),
            (json!({ "options": [], "property": "Due" }), "property"),
            (
                json!({ "name": "Due", "kind": "date", "options": [] }),
                "options",
            ),
        ] {
            assert_eq!(column(wrong.clone()).unwrap_err().field, field, "{wrong}");
        }
    }

    #[test]
    fn a_database_is_made_with_its_columns() {
        let read = |columns: Value| {
            let body =
                json!({ "title": "Tasks", "space_id": SpaceId::generate(), "columns": columns });
            DatabaseDraft::try_from(serde_json::from_value::<NewDatabase>(body).unwrap())
        };
        let status = json!({ "name": "Status", "kind": "select", "options": ["To do", "Done"] });
        assert_eq!(read(json!([status])).unwrap().columns.len(), 1);
        assert_eq!(read(Value::Null).unwrap().columns.len(), 0);
        let wrong = json!({ "name": "Due", "kind": "date", "options": [] });
        assert_eq!(
            read(json!([status, wrong])).unwrap_err().field(),
            "columns[1].options"
        );
        let nowhere: NewDatabase = serde_json::from_value(json!({ "title": "Tasks" })).unwrap();
        assert!(DatabaseDraft::try_from(nowhere).is_err());
    }
}
