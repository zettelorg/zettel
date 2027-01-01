//! What names something that is still to come: it waits in the item of its page until every page is made.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{
    AccessListId, ImportWarning, ItemOrdinal, PageId, PropertyId, WarningCount, WorkspaceId,
};

use super::values::{Pending, Stored, made_by, put_values};
use super::{ImportedCell, Told, new_options};
use crate::codec::decode;
use crate::imports::{ImportJob, ImportStage};
use crate::{DbError, KnownTo, WorkspaceSignal};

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

/// How many bytes of a text are as much as one link.
const BYTES_FOR_A_LINK: usize = 64;

/// How much there is to store of these, counted as links are.
pub(in crate::imports) fn weight(waiting: &[Waiting]) -> i32 {
    let weights = waiting.iter().map(|one| match one {
        Waiting::Value(value) => {
            let cell = &value.cell;
            1 + cell.pages().len() + cell.options().len() + cell.text_bytes() / BYTES_FOR_A_LINK
        }
        Waiting::Relation { .. } => 1,
    });
    i32::try_from(weights.sum::<usize>()).unwrap_or(i32::MAX)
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
/// of. Of an import that did not come to its end it goes on waiting: another one can still make those pages. Returns what there
/// is to announce: somebody can have the pages open.
pub(in crate::imports) async fn put_waiting(
    conn: &mut PgConnection,
    job: &ImportJob,
    notes: &[i32],
) -> Result<Vec<WorkspaceSignal>, DbError> {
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
        return Ok(Vec::new());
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
    let targets = points.iter().map(|(_, property, _)| property.0);
    let targets: Vec<Uuid> = targets.collect();
    let open = made_by(&mut *conn, job, &values).await?;
    let stored = put_values((&mut *conn, job.workspace), (values, &open), &mut told).await?;
    let signals = changed(&mut *conn, job, (&stored, &targets)).await?;
    let mut still = stored.waiting;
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
    let mut weights = Vec::new();
    for (ordinal, (waiting, mut known)) in left {
        told.add_to(ItemOrdinal(decode(ordinal)?), &mut known);
        ordinals.push(ordinal);
        weights.push(weight(&waiting));
        ahead.push(serde_json::to_string(&waiting).map_err(read)?);
        warnings.push(serde_json::to_string(&known).map_err(read)?);
    }
    sqlx::query(
        "UPDATE import_items n SET values_ahead = new.ahead::jsonb, ahead_weight = new.weight, warnings = new.warnings::jsonb
           FROM unnest($3::integer[], $4::text[], $5::text[], $6::integer[]) AS new (ordinal, ahead, warnings, weight)
          WHERE n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = new.ordinal",
    )
    .bind(job.workspace.0)
    .bind(job.import.0)
    .bind(ordinals)
    .bind(ahead)
    .bind(warnings)
    .bind(weights)
    .execute(&mut *conn)
    .await?;
    Ok(signals)
}

/// What is new about pages that have a value more, and about relations that may offer the rows of a database now.
async fn changed(
    conn: &mut PgConnection,
    job: &ImportJob,
    (stored, relations): (&Stored, &[Uuid]),
) -> Result<Vec<WorkspaceSignal>, DbError> {
    let pages: Vec<Uuid> = stored.pages.iter().copied().collect();
    let lists: Vec<(Uuid, Vec<Uuid>)> = sqlx::query_as(
        "SELECT access_list_id, array_agg(id) FROM pages WHERE workspace_id = $1 AND id = ANY($2) GROUP BY access_list_id",
    )
    .bind(job.workspace.0)
    .bind(pages)
    .fetch_all(&mut *conn)
    .await?;
    let values = lists
        .into_iter()
        .map(|(list, pages)| WorkspaceSignal::Values {
            list: AccessListId(list),
            page_ids: pages.into_iter().map(PageId).collect(),
        });
    let mut signals: Vec<_> = values.collect();
    if !stored.added.is_empty() {
        let at = (&mut *conn, job.workspace);
        signals.push(new_options(at, &stored.added, KnownTo::Readers).await?);
    }
    if relations.is_empty() {
        return Ok(signals);
    }
    let shown: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT p.id, p.access_list_id FROM database_columns c
           JOIN pages p ON p.workspace_id = $1 AND p.id = c.database_id
          WHERE c.workspace_id = $1 AND c.property_id = ANY($2)",
    )
    .bind(job.workspace.0)
    .bind(relations)
    .fetch_all(&mut *conn)
    .await?;
    // Every member knows one of the workspace, and nobody but its readers one of a database.
    let is_shared: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM properties WHERE workspace_id = $1 AND id = ANY($2) AND database_id IS NULL)",
    )
    .bind(job.workspace.0)
    .bind(relations)
    .fetch_one(conn)
    .await?;
    let shown = shown.into_iter();
    let databases: Vec<_> = shown
        .map(|(page, list)| (PageId(page), AccessListId(list)))
        .collect();
    signals.push(WorkspaceSignal::PropertiesChanged {
        known: if is_shared {
            KnownTo::Members
        } else {
            KnownTo::Readers
        },
        lists: databases.iter().map(|(_, list)| *list).collect(),
        databases,
    });
    Ok(signals)
}
