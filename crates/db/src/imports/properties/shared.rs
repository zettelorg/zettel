//! The properties of the workspace that an import names: those that are there by their names, and the others new.

use std::collections::{HashMap, HashSet};

use sqlx::FromRow;
use sqlx::types::Uuid;
use zettel_api::{ImportWarning, PropertyId, PropertyKind, PropertyName, WorkspaceRole};

use super::options::Selects;
use super::{ImportedProperty, LEFT_OUT, Origin, Settled, SettledProperties};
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
    async fn read(tx: &mut WorkspaceTx, ids: &[Uuid]) -> Result<Self, DbError> {
        let workspace = tx.scope().workspace_id().0;
        let rows: Vec<There> = sqlx::query_as(
            "SELECT id, folded(name) AS folded, type, role, deleted_at IS NOT NULL AS is_deleted FROM properties
              WHERE workspace_id = $1 AND database_id IS NULL AND (id = ANY($2) OR deleted_at IS NULL)",
        )
        .bind(workspace)
        .bind(ids)
        .fetch_all(tx.conn())
        .await?;
        let count = rows.iter().filter(|row| !row.is_deleted).count();
        let mut known = Self {
            by_id: HashMap::new(),
            by_name: HashMap::new(),
            room: usize::try_from(MOST_PROPERTIES)
                .unwrap_or(0)
                .saturating_sub(count),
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

    /// What becomes of a property. The name that it is made with if there is none.
    fn find(&self, property: &ImportedProperty, names: &Folded) -> Result<Settled, PropertyName> {
        let wanted = PropertyKind::from(property.kind);
        let there = |id, kind| match kind == wanted {
            true => Settled::There {
                id,
                kind,
                is_new: false,
            },
            false => Settled::Lost(ImportWarning::PropertyTaken),
        };
        match self.by_id.get(&property.id) {
            // Somebody has taken it out of the workspace while the import runs.
            Some(None) => return Ok(LEFT_OUT),
            Some(Some(kind)) => return Ok(there(property.id, *kind)),
            None => {}
        }
        let mut others = match property.origin {
            Origin::Workspace => {
                return match self.by_name.get(&names.whole) {
                    Some((id, kind)) => Ok(there(*id, *kind)),
                    // The tags have this name before the first of them is there.
                    None if names.whole == "tags" => {
                        Ok(Settled::Lost(ImportWarning::PropertyTaken))
                    }
                    None => Err(property.name.clone()),
                };
            }
            Origin::Elsewhere { others } => others,
        };
        // There are fewer properties than numbers, so this ends.
        loop {
            let folded = names.numbered(others);
            match self.by_name.get(&folded) {
                Some((id, kind)) if *kind == wanted => return Ok(there(*id, *kind)),
                None if folded != "tags" => return Err(numbered(&property.name, others)),
                Some(_) | None => others += 1,
            }
        }
    }
}

/// How long a name is at most that gets a number: with it, it is no longer than a name can be.
const MOST_BEFORE_A_NUMBER: usize = 85;

fn short(name: &PropertyName) -> String {
    let short: String = name.as_str().chars().take(MOST_BEFORE_A_NUMBER).collect();
    short.trim_end().to_owned()
}

/// What a property is called that has so many others with its name before it: "Status", "Status (2)" and so on.
pub(super) fn numbered(name: &PropertyName, others: usize) -> PropertyName {
    if others == 0 {
        return name.clone();
    }
    let numbered = format!("{} ({})", short(name), others.saturating_add(1));
    PropertyName::try_from(numbered).unwrap_or_else(|_too_long| name.clone())
}

/// A name as Postgres compares names.
struct Folded {
    whole: String,
    /// What stands before a number.
    short: String,
}

impl Folded {
    fn numbered(&self, others: usize) -> String {
        match others {
            0 => self.whole.clone(),
            others => format!("{} ({})", self.short, others.saturating_add(1)),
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
    // Those of the workspace come first where there is not room for all.
    all.sort_by_key(|property| property.origin);
    if all.is_empty() {
        return Ok(SettledProperties::new());
    }
    let scope = tx.scope();
    if !knows_all(scope) || scope.require(WorkspaceRole::Member).is_err() {
        // They have become a guest since they started it, who knows no property of the workspace and makes none.
        let lost = all.iter().map(|property| (property.id, LEFT_OUT));
        return Ok(lost.collect());
    }
    let names = all.iter().map(|property| property.name.as_str().to_owned());
    let names: Vec<String> = names.chain(all.iter().map(|it| short(&it.name))).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut whole = fold(tx.conn(), &names).await?;
    let short = whole.split_off(all.len());
    let folded = whole.into_iter().zip(short);
    let folded = folded.map(|(whole, short)| Folded { whole, short });
    let folded: Vec<Folded> = folded.collect();
    let ids: Vec<Uuid> = all.iter().map(|property| property.id.0).collect();
    let mut known = Known::read(tx, &ids).await?;
    let (mut settled, mut new) = (SettledProperties::new(), Vec::new());
    for (property, folded) in all.into_iter().zip(folded) {
        let found = match (known.find(property, &folded), known.room.checked_sub(1)) {
            (Ok(found), _) => found,
            (Err(_no_room), None) => LEFT_OUT,
            (Err(name), Some(room)) => {
                known.room = room;
                let kind = property.kind.into();
                let folded = fold(tx.conn(), &[name.as_str()]).await?;
                let folded = folded.into_iter().next().unwrap_or_default();
                known.by_name.insert(folded, (property.id, kind));
                new.push(ImportedProperty {
                    name,
                    ..property.clone()
                });
                Settled::There {
                    id: property.id,
                    kind,
                    is_new: true,
                }
            }
        };
        settled.insert(property.id, found);
    }
    insert(tx, None, &new.iter().collect::<Vec<_>>()).await?;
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
    // No database shows one of these yet.
    selects.store(tx.conn(), workspace).await?;
    Ok(())
}
