//! Making databases of new pages: their columns, their views, and what relations lead to.

use std::collections::{BTreeSet, HashMap, HashSet};

use sqlx::types::Uuid;
use zettel_api::{Database, ImportWarning, ItemOrdinal, PageId, PropertyId, PropertyKind};

use super::shared::insert;
use super::views::{Columns, make_views};
use super::waiting::{Waiting, point};
use super::{
    ImportedColumn, ImportedDatabase, ImportedProperties, ImportedProperty, LEFT_OUT, Settled,
    SettledProperties, Told, ValueOf,
};
use crate::DbError;
use crate::properties::fold;
use crate::tags::make_property;
use crate::tree::position::sequence;
use crate::write::WorkspaceTx;

/// The columns of all databases together, a column of the statement at a time.
#[derive(Debug, Default)]
struct NewColumns {
    databases: Vec<Uuid>,
    properties: Vec<Uuid>,
    positions: Vec<String>,
}

/// Sorts out the columns of one database after the other.
struct Sorting<'a> {
    folded: HashMap<&'a str, String>,
    shared: &'a SettledProperties,
    /// `None` if no database shows the tags.
    tags: Option<PropertyId>,
    own: Vec<&'a ImportedProperty>,
    homes: Vec<Uuid>,
    columns: NewColumns,
}

impl<'a> Sorting<'a> {
    /// What the columns are here, by what the views call them. The others are told of.
    fn columns_of(
        &mut self,
        page: PageId,
        columns: &'a [ImportedColumn],
        mut lose: impl FnMut(ImportWarning),
    ) -> Result<Columns, DbError> {
        let (mut names, mut there) = (HashSet::new(), HashSet::new());
        let mut found = Columns::default();
        let mut order = Vec::new();
        for column in columns {
            let folded = column
                .property()
                .map_or("tags", |it| self.name(it.name.as_str()))
                .to_owned();
            let settled = match column {
                _ if order.len() >= Database::MAX_COLUMNS || found.has(column.id()) => LEFT_OUT,
                ImportedColumn::Tags(_) => self.tags.map_or(LEFT_OUT, |id| Settled::There {
                    id,
                    kind: PropertyKind::Tags,
                    is_new: false,
                }),
                ImportedColumn::Shared(property) => {
                    self.shared.get(&property.id).copied().unwrap_or(LEFT_OUT)
                }
                ImportedColumn::Own(property) => Settled::There {
                    id: property.id,
                    kind: property.kind.into(),
                    is_new: true,
                },
            };
            match settled {
                Settled::Lost(why) => lose(why),
                // A name means one column of a database.
                Settled::There { id, .. } if there.contains(&id) || names.contains(&folded) => {
                    lose(ImportWarning::PropertiesLeftOut);
                }
                Settled::There { id, kind, .. } => {
                    there.insert(id);
                    names.insert(folded);
                    order.push(id);
                    found.add(column.id(), (id, kind), column.property());
                    if let ImportedColumn::Own(property) = column {
                        self.own.push(property);
                        self.homes.push(page.0);
                    }
                }
            }
        }
        for (id, position) in order.iter().zip(sequence(order.len())?) {
            self.columns.databases.push(page.0);
            self.columns.properties.push(id.0);
            self.columns.positions.push(position.into());
        }
        Ok(found)
    }

    fn name(&self, name: &str) -> &str {
        self.folded.get(name).map_or("", String::as_str)
    }
}

/// Makes databases of these pages. Says which properties have got an option by that.
pub(super) async fn make(
    tx: &mut WorkspaceTx,
    databases: &[(ItemOrdinal, PageId, &ImportedDatabase)],
    shared: &SettledProperties,
    told: &mut Told,
) -> Result<BTreeSet<PropertyId>, DbError> {
    if databases.is_empty() {
        return Ok(BTreeSet::new());
    }
    let workspace = tx.scope().workspace_id().0;
    let pages = databases.iter().map(|(_, page, _)| page.0);
    let pages: Vec<Uuid> = pages.collect();
    sqlx::query(
        "INSERT INTO databases (workspace_id, page_id) SELECT $1, * FROM unnest($2::uuid[])",
    )
    .bind(workspace)
    .bind(pages)
    .execute(tx.conn())
    .await?;
    let columns = databases.iter().flat_map(|(_, _, it)| &it.columns);
    let columns: Vec<&ImportedColumn> = columns.collect();
    let has_tags = (columns.iter()).any(|column| matches!(column, ImportedColumn::Tags(_)));
    let names = columns.iter().filter_map(|column| column.property());
    let names: Vec<&str> = names.map(|property| property.name.as_str()).collect();
    let folded = fold(tx.conn(), &names).await?;
    let tags = match has_tags {
        true => Some(PropertyId(make_property(tx).await?)),
        false => None,
    };
    let mut sorting = Sorting {
        folded: names.into_iter().zip(folded).collect(),
        shared,
        tags,
        own: Vec::new(),
        homes: Vec::new(),
        columns: NewColumns::default(),
    };
    let mut found = Vec::with_capacity(databases.len());
    for (note, page, database) in databases {
        let lose = |why| told.tell(*note, why, 1);
        let columns = sorting.columns_of(*page, &database.columns, lose)?;
        found.push((*note, *page, database.views.as_slice(), columns));
    }
    let Sorting {
        own,
        homes,
        columns,
        ..
    } = sorting;
    insert(tx, Some(&homes), &own).await?;
    sqlx::query(
        "INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
         SELECT $1, new.database_id, t.id, t.home, new.position
           FROM unnest($2::uuid[], $3::uuid[], $4::text[]) AS new (database_id, id, position)
           JOIN properties t ON t.workspace_id = $1 AND t.id = new.id",
    )
    .bind(workspace)
    .bind(columns.databases)
    .bind(columns.properties)
    .bind(columns.positions)
    .execute(tx.conn())
    .await?;
    make_views(tx, &found, told).await
}

/// Has the relations that were just made offer the rows of the databases that they offered. One that is still to come is waited
/// for.
pub(super) async fn point_relations(
    tx: &mut WorkspaceTx,
    notes: &[(ItemOrdinal, PageId, &ImportedProperties)],
    shared: &SettledProperties,
    told: &mut Told,
) -> Result<Vec<(ItemOrdinal, Waiting)>, DbError> {
    let mut points = Vec::new();
    let mut seen = HashSet::new();
    for (note, _, has) in notes {
        let columns = has.database.iter().flat_map(|it| &it.columns);
        let columns = columns.filter_map(|column| match column {
            ImportedColumn::Tags(_) => None,
            ImportedColumn::Own(property) => Some((property, true)),
            ImportedColumn::Shared(property) => Some((property, false)),
        });
        let values = has.values.iter().filter_map(|value| match &value.of {
            ValueOf::Shared(property) => Some((property, false)),
            ValueOf::Column { .. } => None,
        });
        for (property, is_own) in columns.chain(values) {
            // What was there before leads to where it did.
            let is_new = is_own
                || matches!(
                    shared.get(&property.id),
                    Some(Settled::There { is_new: true, .. })
                );
            if let Some(database) = property.relates_to
                && is_new
                && seen.insert(property.id)
            {
                points.push((*note, property.id, database));
            }
        }
    }
    let workspace = tx.scope().workspace_id();
    point((tx.conn(), workspace), points, told).await
}
