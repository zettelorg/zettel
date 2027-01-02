//! What people see of imports.

use anyhow::anyhow;
use sqlx::postgres::PgArguments;
use sqlx::query::QueryAs;
use sqlx::{FromRow, PgConnection};
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    Import, ImportFile, ImportId, ImportItem, ImportItemFilter, ImportItemState, ImportItems,
    ImportLeft, ImportList, ImportReport, ImportRoom, ImportStatus, ImportWarning, ImportedNote,
    ItemOrdinal, PageId, PartOf, ReportedLabels, UserId, WarningCount, WarningDetails,
    WorkspaceRole,
};

use super::analysis::NoteDetails;
use super::existing::{Charges, Existing, existing};
use super::over::WAITS;
use super::properties::{Expected, expected};
use crate::codec::decode;
use crate::tenancy::{person, read_all};
use crate::tree::part;
use crate::{Db, DbError, Refusal, Scope};

const MIB: i64 = 1 << 20;

/// The imports of `$1` that `$2` may see: their own, or all if `$3`. Go on with an `AND` or an `ORDER BY`.
macro_rules! imports {
    ($rest:literal) => {
        concat!(
            "SELECT i.id, i.file_name, i.created_at, i.created_by, u.display_name, i.status,
                    i.report::text AS report, i.root_page_id, i.problem, i.outcome::text AS outcome,
                    i.made AS left_behind, i.ready_at, i.finished_at, i.record_bytes, i.created_by IS NOT DISTINCT FROM $2 AS is_own,
                    items.made, items.pages, items.files_charge, items.unlinked_charge,
                    greatest(0, s.workspace_quota_bytes - coalesce(w.charged_bytes, 0)) AS free
               FROM imports i CROSS JOIN instance_settings s
               LEFT JOIN users u ON u.id = i.created_by
               LEFT JOIN workspace_storage w ON w.workspace_id = i.workspace_id
              CROSS JOIN LATERAL (
                SELECT count(*) FILTER (WHERE n.state <> 'pending') AS made, count(*) AS pages,
                       coalesce(sum(n.files_charge), 0)::bigint AS files_charge,
                       coalesce(sum(n.unlinked_charge), 0)::bigint AS unlinked_charge
                  FROM import_items n
                 WHERE n.workspace_id = i.workspace_id AND n.import_id = i.id
                   AND n.state IN ('pending', 'imported', 'failed') AND i.status IN ('ready', 'importing')
              ) items
              WHERE i.workspace_id = $1 AND (i.created_by = $2 OR $3) ",
            $rest
        )
    };
}

#[derive(FromRow)]
struct ImportRow {
    id: Uuid,
    file_name: String,
    created_at: OffsetDateTime,
    created_by: Option<Uuid>,
    display_name: Option<String>,
    status: String,
    report: Option<String>,
    root_page_id: Option<Uuid>,
    problem: Option<String>,
    outcome: Option<String>,
    left_behind: Option<i32>,
    ready_at: Option<OffsetDateTime>,
    finished_at: Option<OffsetDateTime>,
    is_own: bool,
    record_bytes: i64,
    made: i64,
    pages: i64,
    files_charge: i64,
    unlinked_charge: i64,
    free: i64,
}

/// A column that the checks of the table promise for this state.
fn there<T>(column: Option<T>) -> Result<T, DbError> {
    column.ok_or_else(|| DbError::Internal(anyhow!("an import lacks what belongs to its state")))
}

fn read_json<T: serde::de::DeserializeOwned>(json: Option<String>) -> Result<T, DbError> {
    serde_json::from_str(&there(json)?).map_err(|error| DbError::Internal(error.into()))
}

/// What is needed, in MiB: a part of one counts as a whole.
fn needed(bytes: i64) -> Result<u32, DbError> {
    decode((bytes + MIB - 1) / MIB)
}

/// What is needed and what is there, from what is charged for the files.
pub(super) fn import_room(files: i64, unlinked: i64, free: i64) -> Result<ImportRoom, DbError> {
    Ok(ImportRoom {
        files_mib: needed(files)?,
        unlinked_files_mib: needed(unlinked)?,
        free_mib: u32::try_from(free / MIB).unwrap_or(u32::MAX),
    })
}

impl ImportRow {
    fn report(&mut self) -> Result<ImportReport, DbError> {
        let mut report: ImportReport = read_json(self.report.take())?;
        if !self.is_own {
            report.labels = ReportedLabels::Private;
        }
        // Until somebody deletes it.
        report.record_mib = needed(self.record_bytes)?;
        Ok(report)
    }

    fn file(&self) -> Result<ImportFile, DbError> {
        if !self.is_own {
            return Ok(ImportFile::Private);
        }
        let name = decode(self.file_name.clone())?;
        Ok(ImportFile::Shown { name })
    }

    fn left(&self) -> Result<ImportLeft, DbError> {
        let Some(root) = self.root_page_id else {
            return Ok(ImportLeft::Nothing);
        };
        Ok(ImportLeft::Pages {
            root_page_id: PageId(root),
            made: decode(there(self.left_behind)?)?,
            record_mib: needed(self.record_bytes)?,
        })
    }

    /// What is there already is about an import that is ready.
    fn status(
        &mut self,
        (existing, expected): &(Existing, Expected),
    ) -> Result<ImportStatus, DbError> {
        Ok(match self.status.as_str() {
            "uploading" => ImportStatus::Uploading,
            "analysing" => ImportStatus::Analysing,
            "ready" => {
                let (now, earlier) = existing.needs(Charges {
                    files: self.files_charge,
                    unlinked: self.unlinked_charge,
                    free: self.free,
                })?;
                let mut report = self.report()?;
                expected.add_to(&mut report.warnings)?;
                ImportStatus::Ready {
                    report,
                    existing: now.existing,
                    room: now.room,
                    earlier,
                    dropped_at: (there(self.ready_at)? + WAITS).into(),
                }
            }
            "importing" => ImportStatus::Running {
                root_page_id: PageId(there(self.root_page_id)?),
                done: decode(self.made)?,
                total: decode(self.pages)?,
            },
            "done" => ImportStatus::Done {
                root_page_id: PageId(there(self.root_page_id)?),
                report: self.report()?,
                outcome: read_json(self.outcome.take())?,
                at: there(self.finished_at)?.into(),
            },
            "failed" => ImportStatus::Failed {
                problem: decode(there(self.problem.as_deref())?)?,
                left: self.left()?,
            },
            "cancelled" => ImportStatus::Cancelled { left: self.left()? },
            other => {
                return Err(DbError::Internal(anyhow!(
                    "{other:?} is no state of an import"
                )));
            }
        })
    }
}

impl ImportRow {
    fn shown(mut self, there: &(Existing, Expected)) -> Result<Import, DbError> {
        let row = &mut self;
        Ok(Import {
            status: row.status(there)?,
            id: ImportId(row.id),
            file: row.file()?,
            created_at: row.created_at.into(),
            by: person(row.created_by, row.display_name.take())?,
        })
    }
}

fn as_viewer<T>(
    sql: &'static str,
    scope: &Scope,
) -> QueryAs<'static, sqlx::Postgres, T, PgArguments>
where
    T: for<'r> FromRow<'r, sqlx::postgres::PgRow>,
{
    sqlx::query_as(sql)
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(scope.acting_role() >= WorkspaceRole::Admin)
}

/// A note with the title of the one above it.
const ITEMS: &str = "SELECT n.ordinal, n.title, above.title AS above, n.note_type, n.state, n.skip_reason,
            n.clone_of, n.page_id, n.warnings::text AS warnings,
            CASE WHEN i.created_by = $2 AND NOT i.raw_goes THEN n.details::text ELSE '[]' END AS details, i.created_by IS NOT DISTINCT FROM $2 AS is_own
       FROM imports i
       JOIN import_items n ON n.workspace_id = i.workspace_id AND n.import_id = i.id
       LEFT JOIN import_items above ON above.workspace_id = n.workspace_id
            AND above.import_id = n.import_id AND above.ordinal = n.parent_ordinal
      WHERE i.workspace_id = $1 AND (i.created_by = $2 OR $3) AND i.id = $4
        AND i.status NOT IN ('uploading', 'analysing')
        AND ($5::text IS NULL OR n.state = $5) AND n.ordinal > $6
        AND ($7::text IS NULL OR n.warnings @> jsonb_build_array(jsonb_build_object('warning', $7)))
      ORDER BY n.ordinal LIMIT $8";

#[derive(FromRow)]
struct ItemRow {
    ordinal: i32,
    title: String,
    above: Option<String>,
    note_type: String,
    state: String,
    skip_reason: Option<String>,
    clone_of: Option<i32>,
    page_id: Option<Uuid>,
    warnings: String,
    /// Nothing for an admin, whose import it is not.
    details: String,
    is_own: bool,
}

impl ItemRow {
    fn state(&self) -> Result<ImportItemState, DbError> {
        let page = || Ok::<_, DbError>(PageId(there(self.page_id)?));
        Ok(match decode(self.state.as_str())? {
            ImportItemFilter::Pending => ImportItemState::Pending,
            ImportItemFilter::Imported => ImportItemState::Imported { page_id: page()? },
            ImportItemFilter::Existing => ImportItemState::Existing { page_id: page()? },
            ImportItemFilter::Failed => ImportItemState::Failed { page_id: page()? },
            ImportItemFilter::Skipped => ImportItemState::Skipped {
                reason: decode(there(self.skip_reason.as_deref())?)?,
            },
            ImportItemFilter::Clone => ImportItemState::Clone {
                of: ItemOrdinal(decode(there(self.clone_of)?)?),
            },
        })
    }
}

/// The same with how many more there are.
fn details(kept: NoteDetails, warnings: &[WarningCount]) -> Vec<WarningDetails> {
    let details = kept.into_iter().map(|(warning, texts)| {
        let told = warnings.iter().find(|told| told.warning == warning);
        let shown = texts
            .iter()
            .fold(0, |sum: u32, text| sum.saturating_add(text.count));
        WarningDetails {
            warning,
            texts,
            more: told.map_or(0, |told| told.count.saturating_sub(shown)),
        }
    });
    details.collect()
}

impl TryFrom<ItemRow> for ImportItem {
    type Error = DbError;

    fn try_from(row: ItemRow) -> Result<Self, DbError> {
        let state = row.state()?;
        let warnings: Vec<WarningCount> = read_json(Some(row.warnings))?;
        let note = if row.is_own {
            ImportedNote::Shown {
                title: row.title,
                above: row.above,
                details: details(read_json(Some(row.details))?, &warnings),
            }
        } else {
            ImportedNote::Private
        };
        Ok(Self {
            ordinal: ItemOrdinal(decode(row.ordinal)?),
            note,
            note_type: row.note_type,
            state,
            warnings,
        })
    }
}

/// What [`Db::import`] gives, asked on `conn`.
///
/// A transaction that answers with the import reads it with this before its `COMMIT`: whoever looks after it
/// says that the database is gone, of a change that is stored.
pub(super) async fn import_on(
    conn: &mut PgConnection,
    scope: &Scope,
    import: ImportId,
) -> Result<Import, DbError> {
    let row = as_viewer::<ImportRow>(imports!("AND i.id = $4"), scope).bind(import.0);
    let row = row.fetch_optional(&mut *conn).await?;
    with_existing(conn, scope, row.ok_or(Refusal::NO_IMPORT)?).await
}

async fn with_existing(
    conn: &mut PgConnection,
    scope: &Scope,
    row: ImportRow,
) -> Result<Import, DbError> {
    // Everybody has one that is ready, at most.
    let there = match row.created_by.filter(|_| row.status == "ready") {
        Some(creator) => {
            let import = (scope.workspace_id(), ImportId(row.id));
            (
                existing(&mut *conn, import, UserId(creator)).await?,
                expected(conn, import, UserId(creator)).await?,
            )
        }
        None => Default::default(),
    };
    row.shown(&there)
}

impl Db {
    /// The caller's imports, newest first: a part of them. An admin gets those of everybody, without what they are about.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn imports(
        &self,
        scope: &Scope,
        wanted: PartOf<ImportList>,
    ) -> Result<ImportList, DbError> {
        let part = imports!("AND i.id < $4 ORDER BY i.id DESC LIMIT $5");
        let rows = as_viewer::<ImportRow>(part, scope)
            .bind(part::before(wanted.after.map(|import| import.0)))
            .bind(part::limit(wanted.limit));
        let mut conn = self.pool.acquire().await?;
        let rows = rows.fetch_all(&mut *conn).await?;
        let (rows, next) = part::cut(rows, wanted.limit, |row| ImportId(row.id));
        let mut items = Vec::new();
        for row in rows {
            items.push(with_existing(&mut conn, scope, row).await?);
        }
        Ok(ImportList { items, next })
    }

    /// One of the imports that [`Db::imports`] lists.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_IMPORT`] for one of somebody else as well, unless the caller is an admin. Otherwise fails
    /// if the query fails.
    pub async fn import(&self, scope: &Scope, import: ImportId) -> Result<Import, DbError> {
        let mut conn = self.pool.acquire().await?;
        import_on(&mut conn, scope, import).await
    }

    /// The items of one of the caller's imports: a part of them. An import that
    /// is not analysed yet has none.
    ///
    /// # Errors
    ///
    /// `not_found` as for [`Db::import`]. Otherwise fails if the query fails.
    pub async fn import_items(
        &self,
        scope: &Scope,
        import: ImportId,
        (state, warning): (Option<ImportItemFilter>, Option<ImportWarning>),
        wanted: PartOf<ImportItems>,
    ) -> Result<ImportItems, DbError> {
        // They count from 0.
        let after = wanted
            .after
            .map_or(-1, |after| i32::try_from(after.0).unwrap_or(i32::MAX));
        let rows = as_viewer::<ItemRow>(ITEMS, scope)
            .bind(import.0)
            .bind(state.map(ImportItemFilter::as_str))
            .bind(after)
            .bind(warning.map(ImportWarning::as_str))
            .bind(part::limit(wanted.limit));
        let rows = rows.fetch_all(&self.pool).await?;
        if rows.is_empty() {
            // Either there are none, or it is not theirs to know.
            self.import(scope, import).await?;
        }
        let items: Vec<ImportItem> = read_all(rows)?;
        let (items, next) = part::cut(items, wanted.limit, |item| item.ordinal);
        Ok(ImportItems { items, next })
    }
}
