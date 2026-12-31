//! The properties of the workspace that an import names: those that are there by their names, and the others new.

use std::collections::{HashMap, HashSet};

use sqlx::FromRow;
use sqlx::types::Uuid;
use zettel_api::{ImportWarning, PropertyId, PropertyKind, WorkspaceRole};

use super::options::Selects;
use super::{ImportedProperty, LEFT_OUT, Settled, SettledProperties};
use crate::DbError;
use crate::properties::{MOST_PROPERTIES, fold, kind_of, knows_all, stored_kind};
use crate::write::WorkspaceTx;

#[derive(FromRow)]
struct There {
    id: Uuid,
    folded: String,
    r#type: String,
    role: Option<String>,
    is_deleted: bool,
}

/// The properties of the workspace, as names find them.
struct Known {
    /// Those that this import may have made. `None` for one that somebody has deleted since.
    by_id: HashMap<PropertyId, Option<PropertyKind>>,
    by_name: HashMap<String, (PropertyId, PropertyKind)>,
    /// How many more there can be.
    room: usize,
}

impl Known {
    async fn read(tx: &mut WorkspaceTx, ids: &[Uuid], names: &[String]) -> Result<Self, DbError> {
        let workspace = tx.scope().workspace_id().0;
        let rows: Vec<There> = sqlx::query_as(
            "SELECT id, folded(name) AS folded, type, role, deleted_at IS NOT NULL AS is_deleted FROM properties
              WHERE workspace_id = $1 AND database_id IS NULL
                AND (id = ANY($2) OR (deleted_at IS NULL AND folded(name) = ANY($3)))",
        )
        .bind(workspace)
        .bind(ids)
        .bind(names)
        .fetch_all(tx.conn())
        .await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM properties WHERE workspace_id = $1 AND database_id IS NULL AND deleted_at IS NULL",
        )
        .bind(workspace)
        .fetch_one(tx.conn())
        .await?;
        let mut known = Self {
            by_id: HashMap::new(),
            by_name: HashMap::new(),
            room: usize::try_from(MOST_PROPERTIES.saturating_sub(count)).unwrap_or(0),
        };
        for row in rows {
            let (id, kind) = (
                PropertyId(row.id),
                kind_of(&row.r#type, row.role.as_deref())?,
            );
            known.by_id.insert(id, (!row.is_deleted).then_some(kind));
            if !row.is_deleted {
                known.by_name.insert(row.folded, (id, kind));
            }
        }
        Ok(known)
    }

    /// What becomes of a property. `None` if it has to be made.
    fn find(&self, property: &ImportedProperty, folded: &str) -> Option<Settled> {
        let wanted = PropertyKind::from(property.kind);
        let there = |id, kind| match kind == wanted {
            true => Settled::There {
                id,
                kind,
                is_new: false,
            },
            false => Settled::Lost(ImportWarning::PropertyTaken),
        };
        match (self.by_id.get(&property.id), self.by_name.get(folded)) {
            // Somebody has taken it out of the workspace while the import runs.
            (Some(None), _) => Some(LEFT_OUT),
            (Some(Some(kind)), _) => Some(there(property.id, *kind)),
            (None, Some((id, kind))) => Some(there(*id, *kind)),
            // The tags have this name before the first of them is there.
            (None, None) if folded == "tags" => Some(Settled::Lost(ImportWarning::PropertyTaken)),
            (None, None) => None,
        }
    }
}

/// Finds these properties, and makes those that are not there, with all of their options.
pub(super) async fn settle(
    tx: &mut WorkspaceTx,
    named: Vec<&ImportedProperty>,
) -> Result<SettledProperties, DbError> {
    // The first page that names one says what it is.
    let mut all = named;
    let mut seen = HashSet::new();
    all.retain(|property| seen.insert(property.id));
    if all.is_empty() {
        return Ok(SettledProperties::new());
    }
    let scope = tx.scope();
    if !knows_all(scope) || scope.require(WorkspaceRole::Member).is_err() {
        // They have become a guest since they started it, who knows no property of the workspace and makes none.
        let lost = all.iter().map(|property| (property.id, LEFT_OUT));
        return Ok(lost.collect());
    }
    let names: Vec<&str> = all.iter().map(|property| property.name.as_str()).collect();
    let folded = fold(tx.conn(), &names).await?;
    let ids: Vec<Uuid> = all.iter().map(|property| property.id.0).collect();
    let mut known = Known::read(tx, &ids, &folded).await?;
    let (mut settled, mut new) = (SettledProperties::new(), Vec::new());
    for (property, folded) in all.into_iter().zip(folded) {
        let found = known.find(property, &folded).unwrap_or_else(|| {
            let Some(room) = known.room.checked_sub(1) else {
                return LEFT_OUT;
            };
            known.room = room;
            let kind = property.kind.into();
            known.by_name.insert(folded, (property.id, kind));
            new.push(property);
            Settled::There {
                id: property.id,
                kind,
                is_new: true,
            }
        });
        settled.insert(property.id, found);
    }
    insert(tx, None, &new).await?;
    Ok(settled)
}

/// Makes properties at home there, with their options, but not what relations lead to.
pub(super) async fn insert(
    tx: &mut WorkspaceTx,
    homes: Option<&[Uuid]>,
    new: &[&ImportedProperty],
) -> Result<(), DbError> {
    if new.is_empty() {
        return Ok(());
    }
    let workspace = tx.scope().workspace_id();
    let homes = homes.map_or_else(
        || vec![None; new.len()],
        |homes| homes.iter().copied().map(Some).collect(),
    );
    let kinds = new.iter().map(|property| stored_kind(property.kind.into()));
    sqlx::query(
        "INSERT INTO properties (workspace_id, id, name, type, database_id)
         SELECT $1, * FROM unnest($2::uuid[], $3::text[], $4::text[], $5::uuid[])",
    )
    .bind(workspace.0)
    .bind(new.iter().map(|property| property.id.0).collect::<Vec<_>>())
    .bind(
        new.iter()
            .map(|property| property.name.as_str())
            .collect::<Vec<_>>(),
    )
    .bind(kinds.collect::<Vec<_>>())
    .bind(homes)
    .execute(tx.conn())
    .await?;
    let options = new.iter().flat_map(|property| &property.options);
    let options: Vec<_> = options.collect();
    let mut selects = Selects::none(tx.conn(), &options).await?;
    for property in new {
        for option in &property.options {
            // Those that are too many are left out where they are named.
            let _placed = selects.find_or_add(property.id, option)?;
        }
    }
    selects.store(tx.conn(), workspace).await
}
