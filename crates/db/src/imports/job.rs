//! What a server has to do for imports, and in whose name.

use anyhow::anyhow;
use futures_util::TryStreamExt as _;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    ImportId, ImportProblem, ItemOrdinal, PageId, TagId, TagName, UnlinkedChoice, UserId,
    WarningCount, WorkspaceId,
};

use crate::body::{Fenced, Writer};
use crate::codec::decode;
use crate::files::BlobRef;
use crate::once::Unnamed;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, Refusal};

/// How many servers may begin with an import without getting on with it. One of those that end in the middle
/// may be stopped by what is in the archive.
pub const MOST_TRIES: i16 = 10;

/// An import that the server has something to do for.
#[derive(Debug, Clone)]
pub struct ImportJob {
    pub(super) workspace: WorkspaceId,
    pub(super) import: ImportId,
    /// Whoever has uploaded it, if their account is still there.
    pub(super) creator: Option<UserId>,
    /// The start of the server that has claimed it. As soon as another one has, this one can do nothing more.
    pub(super) taken_by: Uuid,
    pub stage: ImportStage,
}

/// The ZIP of an import.
#[derive(Debug, Clone)]
pub struct ImportArchive {
    pub blob: BlobRef,
    pub bytes: u64,
    /// How large a file on a page may be, on this server.
    pub max_file_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum ImportStage {
    /// The notes of the export are written down, as far as `listed` of them.
    Listing { archive: ImportArchive, listed: u32 },
    /// The contents of the notes are read.
    Reading { archive: ImportArchive },
    /// Pages are made.
    Running {
        archive: ImportArchive,
        /// The page that everything is put under.
        root: PageId,
        choices: ImportChoices,
    },
    /// It is over, or another one is that has made pages which its own name: links are to be stored. If there was
    /// another reason since, `reasons` is another number, and all of them have to be looked at again.
    Linking { reasons: i32 },
    /// It is over, and somebody has deleted what was kept of the export.
    Clearing,
}

/// What somebody chose when they started an import, as `imports.choices` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportChoices {
    pub tags: Vec<ChosenTag>,
    pub unlinked_attachments: UnlinkedChoice,
    /// The pages that were there already and that a public link shows, below which it may put something: a person has agreed.
    #[serde(default)]
    pub public: Vec<PageId>,
}

/// A label of the export, and the tag that it becomes. By its id, because the tag may get another name while
/// the import runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenTag {
    pub label: TagName,
    pub tag: TagId,
}

/// Where the notes of an import go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlaces {
    /// In their order: parents come first.
    pub places: Vec<NotePlace>,
    /// The SHA-256 of their ids in the export, with a space between two. Whoever reads the export again can see by it
    /// that the numbers still mean the same notes.
    pub fingerprint: Vec<u8>,
}

/// Where the page of a note goes that has one or gets one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotePlace {
    pub ordinal: ItemOrdinal,
    pub page: PageId,
    /// The note above it whose page it goes in; `None` for the root page of the import.
    pub parent: Option<ItemOrdinal>,
}

/// A note whose page is to be made next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingNote {
    pub ordinal: ItemOrdinal,
    /// Those of its attachments that no page shows, by their ids.
    pub unlinked: Vec<String>,
    /// What the analysis has found out about it.
    pub warnings: Vec<WarningCount>,
}

impl ImportStage {
    /// The state of the import, while it is not over.
    pub(super) fn status(&self) -> Option<&'static str> {
        match self {
            Self::Listing { .. } | Self::Reading { .. } => Some("analysing"),
            Self::Running { .. } => Some("importing"),
            Self::Linking { .. } | Self::Clearing => None,
        }
    }

    fn word(&self) -> &'static str {
        match self {
            Self::Listing { .. } => "listing",
            Self::Reading { .. } => "reading",
            Self::Running { .. } => "running",
            Self::Linking { .. } => "linking",
            Self::Clearing => "clearing",
        }
    }
}

impl ImportJob {
    #[must_use]
    pub fn workspace_id(&self) -> WorkspaceId {
        self.workspace
    }

    /// Whoever has uploaded it, if their account is still there. Its pages are made in their name.
    #[must_use]
    pub fn importer(&self) -> Option<UserId> {
        self.creator
    }

    /// For the log, and to tell one from another.
    #[must_use]
    pub fn import_id(&self) -> ImportId {
        self.import
    }
}

#[derive(FromRow)]
struct JobRow {
    workspace_id: Uuid,
    id: Uuid,
    created_by: Option<Uuid>,
    status: String,
    links_due: i32,
    /// How many notes are listed, as long as not all of them are.
    listed: Option<i64>,
    root_page_id: Option<Uuid>,
    choices: Option<String>,
    tries: i16,
    archive_id: Option<Uuid>,
    size_bytes: Option<i64>,
    kind: Option<String>,
    max_file_bytes: i64,
}

/// A column that the checks of the tables promise at this stage.
fn there<T>(column: Option<T>) -> Result<T, DbError> {
    column.ok_or_else(|| DbError::Internal(anyhow!("an import lacks what belongs to its stage")))
}

impl JobRow {
    fn archive(&self, db: &Db) -> Result<ImportArchive, DbError> {
        let place = (WorkspaceId(self.workspace_id), there(self.archive_id)?);
        Ok(ImportArchive {
            blob: BlobRef::stored(db, place, there(self.kind.as_deref())?)?,
            bytes: decode(there(self.size_bytes)?)?,
            max_file_bytes: decode(self.max_file_bytes)?,
        })
    }

    fn stage(&self, db: &Db) -> Result<ImportStage, DbError> {
        Ok(match (self.status.as_str(), self.listed) {
            ("analysing", Some(listed)) => ImportStage::Listing {
                archive: self.archive(db)?,
                listed: decode(listed)?,
            },
            ("analysing", None) => ImportStage::Reading {
                archive: self.archive(db)?,
            },
            ("importing", _) => {
                let choices = serde_json::from_str(there(self.choices.as_deref())?);
                ImportStage::Running {
                    archive: self.archive(db)?,
                    root: PageId(there(self.root_page_id)?),
                    choices: choices.map_err(|error| DbError::Internal(error.into()))?,
                }
            }
            (_over, _) if self.links_due > 0 => ImportStage::Linking {
                reasons: self.links_due,
            },
            (_over, _) => ImportStage::Clearing,
        })
    }

    fn job(&self, db: &Db, epoch: Uuid) -> Result<ImportJob, DbError> {
        Ok(ImportJob {
            workspace: WorkspaceId(self.workspace_id),
            import: ImportId(self.id),
            creator: self.created_by.map(UserId),
            taken_by: epoch,
            stage: self.stage(db)?,
        })
    }
}

/// Whether there is still something to do at the stage `$3`, and it is for the server `$4`.
const IS_DUE: &str = "SELECT EXISTS (
       SELECT 1 FROM imports i JOIN workspaces w ON w.id = i.workspace_id
        WHERE i.workspace_id = $1 AND i.id = $2 AND i.taken_by = $4 AND w.deleted_at IS NULL
          AND CASE $3 WHEN 'listing' THEN i.status = 'analysing' AND i.report IS NULL
                      WHEN 'reading' THEN i.status = 'analysing' AND i.report IS NOT NULL
                      WHEN 'running' THEN i.status = 'importing'
                      WHEN 'linking' THEN i.links_due > 0
                      ELSE i.raw_goes END)";

impl Db {
    /// Waits until there may be something to do for an import, since this was called the last time. It may
    /// miss something, so look from time to time as well.
    pub async fn imports_due(&self) {
        self.imports_due.notified().await;
    }

    /// The import whose turn it is, for one step. Workspaces take turns, so whoever has many notes keeps nobody
    /// waiting who has few. One that [`MOST_TRIES`] servers have begun with in vain fails as `internal`, and is not
    /// among them. Those of a deleted workspace go with it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn claim_import(&self, writer: &Writer) -> Result<Option<ImportJob>, DbError> {
        self.claim(writer, None).await
    }

    /// The same import for its next step, whoever else waits. `None` if there is nothing to do for it now.
    ///
    /// # Errors
    ///
    /// As for [`Db::claim_import`].
    pub async fn claim_same_import(
        &self,
        writer: &Writer,
        import: ImportId,
    ) -> Result<Option<ImportJob>, DbError> {
        self.claim(writer, Some(import)).await
    }

    async fn claim(
        &self,
        writer: &Writer,
        only: Option<ImportId>,
    ) -> Result<Option<ImportJob>, DbError> {
        let epoch = writer.epoch().0;
        loop {
            let newest: Option<Uuid> = sqlx::query_scalar("SELECT epoch FROM server_writer")
                .fetch_optional(&self.pool)
                .await?;
            if newest != Some(epoch) {
                return Err(Fenced.into());
            }
            // Of the workspace that had its last turn longest ago, the import that had.
            let next = sqlx::query_as::<_, JobRow>(
                "WITH next AS (
           SELECT i.workspace_id, i.id FROM imports i JOIN workspaces w ON w.id = i.workspace_id
            WHERE (i.status IN ('analysing', 'importing') OR i.links_due > 0 OR i.raw_goes) AND w.deleted_at IS NULL
              AND EXISTS (SELECT 1 FROM server_writer WHERE epoch = $1) AND ($2::uuid IS NULL OR i.id = $2)
            ORDER BY (SELECT max(o.turn) FROM imports o WHERE o.workspace_id = i.workspace_id) NULLS FIRST,
                     i.turn NULLS FIRST, i.created_at, i.id
            LIMIT 1 FOR UPDATE OF i SKIP LOCKED
         ), taken AS (
           UPDATE imports i SET taken_by = $1, turn = nextval('import_turns'),
                  tries = CASE WHEN i.taken_by IS DISTINCT FROM $1 THEN i.tries + 1 ELSE i.tries END
             FROM next WHERE i.workspace_id = next.workspace_id AND i.id = next.id
           RETURNING i.*
         ) SELECT i.workspace_id, i.id, i.created_by, i.status, i.links_due, i.root_page_id,
                  i.choices::text AS choices, i.tries, i.archive_id, b.size_bytes, d.kind, s.max_file_bytes,
                  CASE WHEN i.status = 'analysing' AND i.report IS NULL THEN
                    (SELECT count(*) FROM import_items n WHERE n.workspace_id = i.workspace_id AND n.import_id = i.id)
                  END AS listed
             FROM taken i
             LEFT JOIN blobs b ON b.workspace_id = i.workspace_id AND b.id = i.archive_id
             LEFT JOIN blob_stores d ON d.id = b.store_id CROSS JOIN instance_settings s",
            );
            let next = next.bind(epoch).bind(only.map(|import| import.0));
            let Some(row) = next.fetch_optional(&self.pool).await? else {
                return Ok(None);
            };
            let job = row.job(self, epoch)?;
            if row.tries <= MOST_TRIES {
                return Ok(Some(job));
            }
            tracing::error!(import = %job.import.0, "an import has stopped the server again and again");
            let _progress = self.fail_import(&job, ImportProblem::Internal).await?;
        }
    }

    /// Drops the files that a batch before this one has stored for no page. A server that was killed in the
    /// middle of one left them, and they would count for the workspace.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn drop_import_leftovers(&self, job: &ImportJob) -> Result<(), DbError> {
        sqlx::query(
            "DELETE FROM blobs WHERE workspace_id = $1 AND import_id = $2 AND state = 'uploading'
                AND EXISTS (SELECT 1 FROM imports WHERE workspace_id = $1 AND id = $2 AND taken_by = $3)",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(job.taken_by)
        .execute(&self.pool)
        .await?;
        self.dropped.notify_one();
        Ok(())
    }

    /// Whether an import still waits for this server to do this. One of a deleted workspace does not.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn is_import_due(&self, job: &ImportJob) -> Result<bool, DbError> {
        let is_due = sqlx::query_scalar(IS_DUE)
            .bind(job.workspace.0)
            .bind(job.import.0)
            .bind(job.stage.word())
            .bind(job.taken_by);
        Ok(is_due.fetch_one(&self.pool).await?)
    }

    /// Every note of an import that has a page or gets one.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn import_places(&self, job: &ImportJob) -> Result<ImportPlaces, DbError> {
        let mut rows = sqlx::query_as::<_, (i32, Uuid, Option<i32>)>(
            "SELECT ordinal, page_id, parent_ordinal FROM import_items
              WHERE workspace_id = $1 AND import_id = $2 AND page_id IS NOT NULL ORDER BY ordinal",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .fetch(&self.pool);
        let mut places = Vec::new();
        while let Some((ordinal, page, parent)) = rows.try_next().await? {
            let parent = parent.map(|parent| Ok::<_, DbError>(ItemOrdinal(decode(parent)?)));
            places.push(NotePlace {
                ordinal: ItemOrdinal(decode(ordinal)?),
                page: PageId(page),
                parent: parent.transpose()?,
            });
        }
        drop(rows);
        let fingerprint = sqlx::query_scalar(
            "SELECT sha256(convert_to(coalesce(string_agg(source_id, ' ' ORDER BY ordinal), ''), 'UTF8'))
               FROM import_items WHERE workspace_id = $1 AND import_id = $2 AND page_id IS NOT NULL",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .fetch_one(&self.pool)
        .await?;
        Ok(ImportPlaces {
            places,
            fingerprint,
        })
    }

    /// The next notes that have no page yet, in their order.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pending_notes(
        &self,
        job: &ImportJob,
        most: u16,
    ) -> Result<Vec<PendingNote>, DbError> {
        let rows: Vec<(i32, Vec<String>, String)> = sqlx::query_as(
            "SELECT ordinal, unlinked, warnings::text FROM import_items
              WHERE workspace_id = $1 AND import_id = $2 AND state = 'pending' ORDER BY ordinal LIMIT $3",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(i64::from(most))
        .fetch_all(&self.pool)
        .await?;
        let notes = rows.into_iter().map(|(ordinal, unlinked, warnings)| {
            let warnings = serde_json::from_str(&warnings);
            Ok(PendingNote {
                ordinal: ItemOrdinal(decode(ordinal)?),
                unlinked,
                warnings: warnings.map_err(|error| DbError::Internal(error.into()))?,
            })
        });
        notes.collect()
    }

    /// A transaction in the name of whoever started a running import, with what they may do now. `None` if the
    /// import is over, or another server goes on with it.
    ///
    /// Fails as [`Refusal::IMPORTER_GONE`] if their account is gone or disabled, or they have left.
    pub(super) async fn write_as_importer(
        &self,
        job: &ImportJob,
    ) -> Result<Option<WorkspaceTx>, DbError> {
        let mut tx = match self.write_as_invitee(job.workspace, Unnamed::Machine).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(None),
            tx => tx?,
        };
        let running: Option<(Option<Uuid>,)> = sqlx::query_as(
            "SELECT u.id FROM imports i
               LEFT JOIN users u ON u.id = i.created_by AND u.disabled_at IS NULL
              WHERE i.workspace_id = $1 AND i.id = $2 AND i.status = 'importing' AND i.taken_by = $3
                FOR UPDATE OF i",
        )
        .bind(job.workspace.0)
        .bind(job.import.0)
        .bind(job.taken_by)
        .fetch_optional(tx.conn())
        .await?;
        let Some((importer,)) = running else {
            return Ok(None);
        };
        let importer = UserId(importer.ok_or(Refusal::IMPORTER_GONE)?);
        match tx.go_on_as(importer).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => Err(Refusal::IMPORTER_GONE.into()),
            tx => tx.map(Some),
        }
    }
}
