//! A database: a page whose subpages are its rows, with columns and views.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{DeletedColumn, NewProperty, PageId, Property, PropertyId, View};

/// What kind of page a page is. A row is a page like any other: its parent, a database, says that it is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    Page,
    /// Its subpages are its rows. The tree does not list them.
    Database,
}

/// What a database is made of, as far as the reader knows it. Its rows are asked for by themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Database {
    pub page_id: PageId,
    /// In their order, at most 100.
    pub columns: Vec<Property>,
    /// In their order, at most 50. A database always has one.
    pub views: Vec<View>,
    /// Only for somebody who can bring them back.
    pub deleted: Vec<DeletedColumn>,
}

impl Database {
    pub const MAX_COLUMNS: usize = 100;
    pub const MAX_VIEWS: usize = 50;
}

/// Where a column goes among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum ColumnPlace {
    First,
    Last,
    After { property_id: PropertyId },
}

/// A column for a database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "column", rename_all = "snake_case")]
pub enum NewColumn {
    /// A property of its own, which only the rows of this database have.
    New {
        property: NewProperty,
        to: ColumnPlace,
    },
    /// A property of the workspace, such as the tags.
    Existing {
        property_id: PropertyId,
        to: ColumnPlace,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
pub struct ColumnMove {
    pub to: ColumnPlace,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PageKind::export_all(config)?;
    Database::export_all(config)?;
    NewColumn::export_all(config)?;
    ColumnMove::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_column_is_new_or_of_the_workspace() {
        let property = PropertyId::generate();
        let columns = [
            json!({ "column": "existing", "property_id": property, "to": { "to": "first" } }),
            json!({
                "column": "new",
                "property": { "name": "Due", "kind": { "kind": "date" } },
                "to": { "to": "after", "property_id": property },
            }),
        ];
        for column in columns {
            let read: NewColumn = serde_json::from_value(column.clone()).unwrap();
            assert_eq!(serde_json::to_value(read).unwrap(), column);
        }
    }
}
