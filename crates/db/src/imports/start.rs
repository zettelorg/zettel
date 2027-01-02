//! Starting an import that somebody has read the report of.

use std::collections::HashMap;

use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, BlockColor, Import, ImportId, ImportReport, ImportSource, Made,
    PageTitle, ReportedLabels, StartImport, TagName, UnlinkedChoice, UserId, WorkspaceRole,
};

use super::existing::{goes_on, mark_existing};
use super::job::{ChosenTag, ImportChoices};
use super::list::{import_on, import_room};
use crate::codec::uuids;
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
        ImportSource::Notion => "Imported from Notion",
    })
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
    /// can be opened by the caller. A page that they cannot open is not mentioned: the note is imported. Of a folder that is so
    /// only if the import goes on with an earlier one: see [`EarlierFolder`](zettel_api::EarlierFolder).
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_IMPORT`]; [`Refusal::NOT_YOUR_IMPORT`]; [`Refusal::IMPORT_NOT_READY`];
    /// [`Refusal::NO_SUCH_LABEL`]; [`Refusal::NO_FOLDER`]; [`Refusal::NO_EARLIER_FOLDER`]; [`Refusal::NO_ROOM_FOR_IMPORT`]; `conflict` if the workspace would have more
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
        let source = import_row.source()?;
        let title = root_title(source);
        let is_folder = matches!(source, ImportSource::Markdown | ImportSource::Obsidian);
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
            public: Vec::new(),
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
        let goes_on = goes_on(&mut tx, import, (is_folder, start.earlier_folder)).await?;
        let public = mark_existing(&mut tx, import, (&goes_on, start.unlinked_attachments)).await?;
        if !public.is_empty() {
            sqlx::query(
                "UPDATE imports SET choices = choices || jsonb_build_object('public', $3::uuid[])
                  WHERE workspace_id = $1 AND id = $2",
            )
            .bind(scope.workspace_id().0)
            .bind(import.0)
            .bind(uuids(&public))
            .execute(tx.conn())
            .await?;
        }
        check_room(&mut tx, import, start.unlinked_attachments).await?;
        tx.tell_made(Made::Page { page_id: root });
        let started = import_on(tx.conn(), scope, import).await?;
        tx.commit().await?;
        Ok(started)
    }
}
