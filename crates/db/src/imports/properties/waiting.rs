//! What names something that is still to come: it waits in the item of its page until every page is made.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{ImportWarning, ItemOrdinal, PageId, PropertyId, WarningCount, WorkspaceId};

use super::values::{Pending, put_values};
use super::{ImportedCell, Told};
use crate::DbError;
use crate::codec::decode;
use crate::imports::{ImportJob, ImportStage};

/// As it is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::imports) enum Waiting {
    Value(WaitingValue),
    /// A relation that offers the rows of a database.
    Relation {
        property: PropertyId,
        database: PageId,
    },
}

/// A value whose property is still to come, or the pages of a relation that are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(in crate::imports) struct WaitingValue {
    page: PageId,
    property: PropertyId,
    /// The database that the property belongs to. `None`: the workspace.
    home: Option<PageId>,
    cell: ImportedCell,
}

impl From<Pending> for WaitingValue {
    fn from(value: Pending) -> Self {
        let Pending {
            note: _,
            page,
            property,
            home,
            cell,
        } = value;
        Self {
            page,
            property,
            home,
            cell,
        }
    }
}

impl Waiting {
    /// Says of something that nothing waits for any more that it stays out.
    fn give_up(&self, note: ItemOrdinal, told: &mut Told) {
        match self {
            Self::Value(value) => match value.cell.pages().len() {
                0 => told.tell(note, ImportWarning::PropertiesLeftOut, 1),
                pages => told.tell(note, ImportWarning::RelationsLeftOut, pages),
            },
            Self::Relation { .. } => told.tell(note, ImportWarning::RelationsLeftOut, 1),
        }
    }
}

/// Has relations offer the rows of these databases. Returns those that wait for theirs.
pub(super) async fn point(
    (conn, workspace): (&mut PgConnection, WorkspaceId),
    points: Vec<(ItemOrdinal, PropertyId, PageId)>,
    told: &mut Told,
) -> Result<Vec<(ItemOrdinal, Waiting)>, DbError> {
    if points.is_empty() {
        return Ok(Vec::new());
    }
    let targets: Vec<Uuid> = points.iter().map(|(.., database)| database.0).collect();
    let there: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT p.id, d.page_id IS NOT NULL FROM pages p
           LEFT JOIN databases d ON d.workspace_id = $1 AND d.page_id = p.id
          WHERE p.workspace_id = $1 AND p.id = ANY($2)",
    )
    .bind(workspace.0)
    .bind(targets)
    .fetch_all(&mut *conn)
    .await?;
    let there: HashMap<Uuid, bool> = there.into_iter().collect();
    let (mut waiting, mut properties, mut databases) = (Vec::new(), Vec::new(), Vec::new());
    for (note, property, database) in points {
        match there.get(&database.0) {
            Some(true) => {
                properties.push(property.0);
                databases.push(database.0);
            }
            // It is a page, and no database here.
            Some(false) => told.tell(note, ImportWarning::RelationsLeftOut, 1),
            None => waiting.push((note, Waiting::Relation { property, database })),
        }
    }
    // Whoever has said since what it leads to is right.
    sqlx::query(
        "UPDATE properties t SET points_at = new.database_id
           FROM unnest($2::uuid[], $3::uuid[]) AS new (id, database_id)
          WHERE t.workspace_id = $1 AND t.id = new.id AND t.type = 'relation' AND t.points_at IS NULL",
    )
    .bind(workspace.0)
    .bind(properties)
    .bind(databases)
    .execute(&mut *conn)
    .await?;
    Ok(waiting)
}

/// A note with what waits there, and what is known to be lost of it.
type Row = (i32, String, String);

/// Stores what waits with these notes, as far as it can be by now. Once every page of the import is there, what is left is told
/// of. Of an import that did not come to its end it goes on waiting: another one can still make those pages.
pub(in crate::imports) async fn put_waiting(
    conn: &mut PgConnection,
    job: &ImportJob,
    notes: &[i32],
) -> Result<(), DbError> {
    let read = |error| DbError::Internal(anyhow::Error::from(error));
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT ordinal, values_ahead::text, warnings::text FROM import_items
          WHERE workspace_id = $1 AND import_id = $2 AND ordinal = ANY($3) AND values_ahead <> '[]'",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(notes)
    .fetch_all(&mut *conn)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut told = Told::default();
    let (mut values, mut points) = (Vec::new(), Vec::new());
    let mut left: BTreeMap<i32, (Vec<Waiting>, Vec<WarningCount>)> = BTreeMap::new();
    for (ordinal, waiting, warnings) in rows {
        let note = ItemOrdinal(decode(ordinal)?);
        let waiting: Vec<Waiting> = serde_json::from_str(&waiting).map_err(read)?;
        let warnings = serde_json::from_str(&warnings).map_err(read)?;
        left.insert(ordinal, (Vec::new(), warnings));
        for one in waiting {
            match one {
                Waiting::Value(WaitingValue {
                    page,
                    property,
                    home,
                    cell,
                }) => values.push(Pending {
                    note,
                    page,
                    property,
                    home,
                    cell,
                }),
                Waiting::Relation { property, database } => {
                    points.push((note, property, database));
                }
            }
        }
    }
    let mut still = put_values((&mut *conn, job.workspace), values, &mut told).await?;
    still.extend(point((&mut *conn, job.workspace), points, &mut told).await?);
    let goes_on = matches!(job.stage, ImportStage::Linking { .. });
    for (note, one) in still {
        if !goes_on {
            one.give_up(note, &mut told);
        } else if let Some((waiting, _)) = left.get_mut(&decode(note.0)?) {
            waiting.push(one);
        }
    }
    let (mut ordinals, mut ahead, mut warnings) = (Vec::new(), Vec::new(), Vec::new());
    for (ordinal, (waiting, mut known)) in left {
        told.add_to(ItemOrdinal(decode(ordinal)?), &mut known);
        ordinals.push(ordinal);
        ahead.push(serde_json::to_string(&waiting).map_err(read)?);
        warnings.push(serde_json::to_string(&known).map_err(read)?);
    }
    sqlx::query(
        "UPDATE import_items n SET values_ahead = new.ahead::jsonb, warnings = new.warnings::jsonb
           FROM unnest($3::integer[], $4::text[], $5::text[]) AS new (ordinal, ahead, warnings)
          WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = new.ordinal",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(ordinals)
    .bind(ahead)
    .bind(warnings)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
