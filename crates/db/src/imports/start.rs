//! Starting an import that somebody has read the report of.

use std::collections::HashMap;

use serde::Deserialize;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, BlockColor, Import, ImportId, ImportReport, ImportSource, Made,
    PageTitle, ReportedLabels, StartImport, TagName, UnlinkedChoice, UserId, WorkspaceId,
    WorkspaceRole,
};

use super::job::{ChosenTag, ImportChoices};
use super::list::{import_on, import_room};
use crate::access::{as_person, as_reader, readable_cte};
use crate::public::Publicity;
use crate::tags::ensure_colored_tags;
use crate::tree::insert_import_root;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// What the page is called that everything is put under.
fn root_title(source: ImportSource) -> PageTitle {
    PageTitle::nearest(match source {
        ImportSource::Trilium => "Imported from Trilium",
        ImportSource::Zettel => "Imported from Zettel",
        ImportSource::Markdown => "Imported from Markdown",
        ImportSource::Obsidian => "Imported from Obsidian",
    })
}

/// `known`: what earlier imports have of the pending notes of `$5`, whoever made them. `made`: those of them whose page
/// is there and can be opened by the caller. `found`: for each note the newest of these.
///
/// A page that they cannot open is as good as none, and nothing here says that it is there. Every program
/// gives a note an id that no other has. Trilium has a few that are the same in each instance, such as `root`. Two people who both
/// import theirs would find each other's by those. So such an id only counts between two imports that have
/// another note in common.
///
/// A note in a folder of Markdown has no id at all: it is known by its path, which begins with a `/`. Two folders that have
/// nothing to do with each other can both have a `README.md` and a note for each day. So paths only count between two imports of
/// one folder, and that they are if at least half of the notes that both have say the same: `is_same`. A note of a folder that was
/// moved or renamed since is another one.
///
/// The notes were stored a moment ago, so Postgres does not know yet how many there are. The `OFFSET 0` keeps it
/// from comparing all of them with all others: each is looked up by its id.
macro_rules! existing_cte {
    () => {
        concat!(
            readable_cte!(),
            ", known AS MATERIALIZED (
       SELECT n.ordinal, n.source_id ~ '^(root$|_|/)' AS is_in_all,
              n.source_sum = old.source_sum AS is_same, old.import_id, old.page_id, old.state,
              n.is_hopeless, n.files_charge, n.unlinked_charge
         FROM import_items n
        CROSS JOIN LATERAL (
          SELECT o.workspace_id, o.import_id, o.page_id, o.state, o.source_sum FROM import_items o
           WHERE o.source_id = n.source_id AND o.state <> 'skipped' AND o.state <> 'clone' OFFSET 0) old
        WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.state = 'pending'
          AND old.workspace_id = $1 AND old.import_id <> $5
     ), alike AS (
       SELECT import_id FROM known GROUP BY import_id
       HAVING bool_or(NOT is_in_all)
           OR count(is_same) > 0 AND 2 * count(*) FILTER (WHERE is_same) >= count(is_same)
     ), made AS (
       SELECT k.ordinal, k.import_id, p.id AS page_id, k.files_charge, k.unlinked_charge
         FROM known k JOIN pages p ON p.workspace_id = $1 AND p.id = k.page_id AND p.trashed_at IS NULL
        WHERE (k.state = 'imported' OR k.state = 'failed' AND k.is_hopeless)
          AND p.access_list_id IN (SELECT id FROM readable)
          AND (NOT k.is_in_all OR k.import_id IN (SELECT import_id FROM alike))
     ), found AS (
       SELECT DISTINCT ON (ordinal) * FROM made ORDER BY ordinal, import_id DESC
     )"
        )
    };
}

const MARK_EXISTING: &str = concat!(
    existing_cte!(),
    " UPDATE import_items n SET state = 'existing', page_id = found.page_id, files_charge = 0, unlinked_charge = 0,
            warnings = '[]'
        FROM found WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = found.ordinal
      RETURNING n.ordinal"
);

/// Gives the notes that get a page now the ids that these were to have in an import that did not come to its end. The
/// pages which that has made name them already. It is one of the caller, or one that has made pages which they can open:
/// of any other they must not find out that it was there.
const TAKE_OVER_IDS: &str = concat!(
    existing_cte!(),
    ", promised AS (
       SELECT DISTINCT ON (k.ordinal) k.ordinal, k.page_id
         FROM known k JOIN imports i ON i.workspace_id = $1 AND i.id = k.import_id
        WHERE k.state = 'pending' AND i.status IN ('failed', 'cancelled')
          AND (i.created_by = $2 OR k.import_id IN (SELECT import_id FROM made))
          AND (NOT k.is_in_all OR k.import_id IN (SELECT import_id FROM alike))
          AND NOT EXISTS (SELECT 1 FROM pages p WHERE p.workspace_id = $1 AND p.id = k.page_id)
        ORDER BY k.ordinal, k.import_id IN (SELECT import_id FROM made) DESC, k.import_id DESC
     ) UPDATE import_items n SET page_id = promised.page_id
         FROM promised WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = promised.ordinal
       RETURNING n.ordinal"
);

const COUNT_EXISTING: &str = concat!(
    existing_cte!(),
    " SELECT count(*) AS notes, coalesce(sum(files_charge), 0)::bigint AS files_charge,
             coalesce(sum(unlinked_charge), 0)::bigint AS unlinked_charge FROM found"
);

/// The notes of an import that have a page already, and what their files would count for the workspace.
#[derive(Debug, Default, FromRow)]
pub(super) struct Existing {
    pub(super) notes: i64,
    pub(super) files_charge: i64,
    pub(super) unlinked_charge: i64,
}

/// What would be marked if `creator` started the import now.
pub(super) async fn existing(
    conn: &mut PgConnection,
    (workspace, import): (WorkspaceId, ImportId),
    creator: UserId,
) -> Result<Existing, DbError> {
    let counted = as_person::<Existing>(COUNT_EXISTING, workspace, creator, AccessLevel::Full);
    Ok(counted.bind(import.0).fetch_one(conn).await?)
}

#[derive(FromRow)]
struct WaitingRow {
    created_by: Option<Uuid>,
    status: String,
    report: Option<String>,
}

/// An import that the caller can see, with its row locked.
async fn seen(tx: &mut WorkspaceTx, import: ImportId) -> Result<WaitingRow, DbError> {
    let row: Option<WaitingRow> = sqlx::query_as(
        "SELECT created_by, status, report::text AS report FROM imports
          WHERE workspace_id = $1 AND id = $2 AND (created_by = $3 OR $4) FOR UPDATE",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(import.0)
    .bind(tx.scope().user_id().0)
    .bind(tx.scope().acting_role() >= WorkspaceRole::Admin)
    .fetch_optional(tx.conn())
    .await?;
    row.ok_or_else(|| Refusal::NO_IMPORT.into())
}

impl WaitingRow {
    /// Where the export comes from, as far as it is known.
    fn source(&self) -> Result<ImportSource, DbError> {
        #[derive(Deserialize)]
        struct Said {
            #[serde(default)]
            source: ImportSource,
        }
        let said = self.report.as_deref().map(serde_json::from_str::<Said>);
        let said = said.transpose();
        let said = said.map_err(|error| DbError::Internal(error.into()))?;
        Ok(said.map(|said| said.source).unwrap_or_default())
    }

    /// The report, if the import waits.
    fn report(self) -> Result<ImportReport, DbError> {
        let report = self.report.filter(|_| self.status == "ready");
        let report = report.ok_or(Refusal::IMPORT_NOT_READY)?;
        serde_json::from_str(&report).map_err(|error| DbError::Internal(error.into()))
    }
}

/// The tags that the chosen labels become. Those that are not there yet are made.
async fn chosen_tags(
    tx: &mut WorkspaceTx,
    report: &ImportReport,
    chosen: &[TagName],
) -> Result<Vec<ChosenTag>, DbError> {
    let offered: HashMap<&TagName, Option<BlockColor>> = match &report.labels {
        ReportedLabels::Shown { tags } => tags.iter().map(|tag| (&tag.name, tag.color)).collect(),
        ReportedLabels::Private => HashMap::new(),
    };
    let colored = chosen
        .iter()
        .map(|label| Some((label, *offered.get(label)?)));
    let colored: Option<Vec<_>> = colored.collect();
    let colored = colored.ok_or(Refusal::NO_SUCH_LABEL)?;
    let tags = ensure_colored_tags(tx, &colored).await?;
    let labels = chosen.iter().cloned();
    let tags = labels
        .zip(tags)
        .map(|(label, tag)| ChosenTag { label, tag });
    Ok(tags.collect())
}

/// Fails unless the workspace has room for the files of all notes that become pages now.
async fn check_room(
    tx: &mut WorkspaceTx,
    import: ImportId,
    unlinked: UnlinkedChoice,
) -> Result<(), DbError> {
    let (files, unlinked_files, free): (i64, i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(files_charge), 0)::bigint, coalesce(sum(unlinked_charge), 0)::bigint,
                (SELECT greatest(0, s.workspace_quota_bytes - coalesce(
                          (SELECT charged_bytes FROM workspace_storage WHERE workspace_id = $1), 0))
                   FROM instance_settings s)
           FROM import_items WHERE workspace_id = $1 AND import_id = $2 AND state = 'pending'",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(import.0)
    .fetch_one(tx.conn())
    .await?;
    let room = import_room(files, unlinked_files, free)?;
    let needed = match unlinked {
        UnlinkedChoice::Append => room.files_mib.saturating_add(room.unlinked_files_mib),
        UnlinkedChoice::Leave => room.files_mib,
    };
    if needed > room.free_mib {
        return Err(Refusal::NO_ROOM_FOR_IMPORT.into());
    }
    Ok(())
}

impl Db {
    /// Starts an import that is ready: makes its root page under the chosen parent and the chosen tags, and
    /// marks as `existing` every note whose page is there from an earlier import, outside of the trash, and
    /// can be opened by the caller. A page that they cannot open is not mentioned: the note is imported.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_IMPORT`]; [`Refusal::NOT_YOUR_IMPORT`]; [`Refusal::IMPORT_NOT_READY`];
    /// [`Refusal::NO_SUCH_LABEL`]; [`Refusal::NO_ROOM_FOR_IMPORT`]; `conflict` if the workspace would have more
    /// than 5,000 tags; [`Refusal::WOULD_BE_PUBLIC`]; [`Constraint::ImportRunning`](crate::Constraint::ImportRunning); and as for a new page in
    /// the parent. Otherwise fails if a query fails.
    pub async fn start_import(
        &self,
        scope: &Scope,
        import: ImportId,
        start: &StartImport,
    ) -> Result<Import, DbError> {
        let started = retry(|| self.start_import_once(scope, import, start)).await?;
        self.imports_due.notify_one();
        Ok(started)
    }

    async fn start_import_once(
        &self,
        scope: &Scope,
        import: ImportId,
        start: &StartImport,
    ) -> Result<Import, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        let import_row = seen(&mut tx, import).await?;
        let title = root_title(import_row.source()?);
        let root = insert_import_root(&mut tx, start.parent, &title).await;
        // Whoever cannot open the parent hears of nothing else. That an admin may not write there is not the
        // reason why they cannot start the import of somebody else.
        let is_unseen =
            matches!(&root, Err(DbError::Refused(why)) if why.code == ApiErrorCode::NotFound);
        let is_own = import_row.created_by.map(UserId) == Some(scope.user_id());
        if !is_own && !is_unseen {
            return Err(Refusal::NOT_YOUR_IMPORT.into());
        }
        let root = root?;
        // It will have everything that comes out of the archive.
        tx.agree_to_publish(root, Publicity::NotPublic, AccessLevel::Full)
            .await?;
        let report = import_row.report()?;
        let choices = ImportChoices {
            tags: chosen_tags(&mut tx, &report, &start.tags).await?,
            unlinked_attachments: start.unlinked_attachments,
        };
        // Before what takes long: another one that runs refuses this one.
        sqlx::query(
            "UPDATE imports SET status = 'importing', root_page_id = $3, choices = $4::jsonb, tries = 0
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(import.0)
        .bind(root.0)
        .bind(
            serde_json::to_string(&choices).map_err(|error| DbError::Internal(error.into()))?,
        )
        .execute(tx.conn())
        .await?;
        // First the ids: which import they come from is seen by the pages that it has made of the other notes.
        let taken_over = as_reader::<(i32,)>(TAKE_OVER_IDS, tx.scope()).bind(import.0);
        taken_over.fetch_all(tx.conn()).await?;
        let marked = as_reader::<(i32,)>(MARK_EXISTING, tx.scope()).bind(import.0);
        marked.fetch_all(tx.conn()).await?;
        check_room(&mut tx, import, start.unlinked_attachments).await?;
        tx.tell_made(Made::Page { page_id: root });
        let started = import_on(tx.conn(), scope, import).await?;
        tx.commit().await?;
        Ok(started)
    }
}
