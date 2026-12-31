//! Imports at every stage, written with SQL alone.

use anyhow::ensure;
use sha2::{Digest as _, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{
    ImportId, ImportItemFilter, ImportOutcome, ImportReport, ImportSkip, ImportSource,
    ImportWarning, PageId, ParentRef, ReportedLabels, SkipCount, TagCandidate, TypeCount,
    WarningTotal, WorkspaceId,
};

use super::pages::{PageWorld, TestSpace, Tree};
use super::people::Actor;
use super::world::Fixture;
use crate::TestDb;

/// What stands for the ZIP. Nothing here can be unpacked.
const ARCHIVE: &[u8] = b"PK\x05\x06 not really";

/// What was chosen when an import was started, as the server keeps it.
const CHOICES: &str = r#"{"tags": [], "unlinked_attachments": "leave"}"#;

/// The notes of every import here: the title, the type, the note above, and why it is skipped or what it is
/// a further place of.
const NOTES: [(&str, &str, Option<i32>, Fate); 5] = [
    ("Journal", "text", None, Fate::Page),
    ("Tuesday", "text", Some(0), Fate::Page),
    ("Sketch", "canvas", Some(0), Fate::Skipped),
    ("Damaged", "text", None, Fate::Page),
    ("Tuesday", "text", None, Fate::CloneOf(1)),
];

#[derive(Debug, Clone, Copy)]
enum Fate {
    Page,
    Skipped,
    CloneOf(i32),
}

/// Makes the imports of one workspace.
#[derive(Debug, Clone, Copy)]
pub struct Imports<'a> {
    pool: &'a PgPool,
    workspace: WorkspaceId,
}

impl<'a> Imports<'a> {
    #[must_use]
    pub fn new(db: &'a TestDb, workspace: &Fixture) -> Self {
        Self {
            pool: db.pool(),
            workspace: workspace.id,
        }
    }

    /// An import that is analysed and waits for the person who made it. It has its archive, and five items.
    ///
    /// # Errors
    ///
    /// Fails if that person has one that waits already, and if a statement does, like everything here.
    pub async fn ready(&self, by: &Actor, file_name: &str) -> anyhow::Result<ImportId> {
        let id = ImportId::generate();
        sqlx::query(
            "WITH archive AS (
               INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes, sha256,
                                  media_type)
               VALUES ($1, uuidv7(), 1, 'archive', $5, storage_charge($5), $6, 'application/zip') RETURNING id
             ), chunk AS (
               INSERT INTO blob_chunks (workspace_id, blob_id, seq, data) SELECT $1, id, 0, $7 FROM archive
             ) INSERT INTO imports (workspace_id, id, status, file_name, archive_id, report, created_by,
                                    ready_at)
               SELECT $1, $2, 'ready', $3, id, $4::jsonb, $8, now() FROM archive",
        )
        .bind(self.workspace.0)
        .bind(id.0)
        .bind(file_name)
        .bind(serde_json::to_string(&report()?)?)
        .bind(i64::try_from(ARCHIVE.len())?)
        .bind(Sha256::digest(ARCHIVE).to_vec())
        .bind(ARCHIVE)
        .bind(by.id.0)
        .execute(self.pool)
        .await?;
        for (ordinal, (title, note_type, parent, fate)) in (0_i32..).zip(NOTES) {
            self.item(id, ordinal, (title, note_type, parent), fate)
                .await?;
        }
        Ok(id)
    }

    async fn item(
        &self,
        import: ImportId,
        ordinal: i32,
        (title, note_type, parent): (&str, &str, Option<i32>),
        fate: Fate,
    ) -> anyhow::Result<()> {
        let (state, page, reason, clone_of) = match fate {
            Fate::Page => (
                ImportItemFilter::Pending,
                Some(PageId::generate().0),
                None,
                None,
            ),
            Fate::Skipped => (
                ImportItemFilter::Skipped,
                None,
                Some(ImportSkip::UnsupportedType.as_str()),
                None,
            ),
            Fate::CloneOf(of) => (ImportItemFilter::Clone, None, None, Some(of)),
        };
        sqlx::query(
            "INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, title, note_type,
                                       parent_ordinal, state, page_id, skip_reason, clone_of, raw,
                                       warnings, is_read)
             VALUES ($1, $2, $3, 'note' || coalesce($10, $3), $4, $5, $6, $7, $8, $9, $10,
                     jsonb_build_object('title', $4::text, 'type', $5::text),
                     CASE $4 WHEN 'Damaged' THEN '[{\"warning\": \"damaged_content\", \"count\": 1}]'::jsonb
                             ELSE '[]' END, TRUE)",
        )
        .bind(self.workspace.0)
        .bind(import.0)
        .bind(ordinal)
        .bind(title)
        .bind(note_type)
        .bind(parent)
        .bind(state.as_str())
        .bind(page)
        .bind(reason)
        .bind(clone_of)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// Starts a ready import, so far that `root` is there and its first note is `page`.
    ///
    /// # Errors
    ///
    /// Fails if another one runs in the workspace, or this one was not ready.
    pub async fn start(&self, import: ImportId, root: PageId, page: PageId) -> anyhow::Result<()> {
        let started = sqlx::query(
            "WITH item AS (
               UPDATE import_items SET state = 'imported', page_id = $4
                WHERE workspace_id = $1 AND import_id = $2 AND ordinal = 0
             ) UPDATE imports SET status = 'importing', root_page_id = $3,
                    choices = $5::jsonb
                WHERE workspace_id = $1 AND id = $2 AND status = 'ready'",
        )
        .bind(self.workspace.0)
        .bind(import.0)
        .bind(root.0)
        .bind(page.0)
        .bind(CHOICES)
        .execute(self.pool)
        .await?;
        ensure!(started.rows_affected() == 1, "it was not ready");
        Ok(())
    }

    /// Ends a running import as [`outcome`](Self::outcome) says, and lets go of its archive.
    ///
    /// # Errors
    ///
    /// Fails if it does not run.
    pub async fn finish(&self, import: ImportId) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE import_items SET state = CASE ordinal WHEN 1 THEN 'existing' ELSE 'failed' END
              WHERE workspace_id = $1 AND import_id = $2 AND state = 'pending'",
        )
        .bind(self.workspace.0)
        .bind(import.0)
        .execute(self.pool)
        .await?;
        let archive: Option<Uuid> = sqlx::query_scalar(
            "UPDATE imports SET status = 'done', archive_id = NULL, finished_at = now(),
                    outcome = $3::jsonb
              WHERE workspace_id = $1 AND id = $2 AND status = 'importing' RETURNING old.archive_id",
        )
        .bind(self.workspace.0)
        .bind(import.0)
        .bind(serde_json::to_string(&Self::outcome())?)
        .fetch_one(self.pool)
        .await?;
        sqlx::query("DELETE FROM blobs WHERE workspace_id = $1 AND id = $2")
            .bind(self.workspace.0)
            .bind(archive)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    /// What became of the notes of an import that is over.
    #[must_use]
    pub fn outcome() -> ImportOutcome {
        ImportOutcome {
            imported: 1,
            existing: 1,
            skipped: 1,
            failed: 1,
            warnings: warnings(),
        }
    }
}

fn warnings() -> Vec<WarningTotal> {
    vec![WarningTotal {
        warning: ImportWarning::DamagedContent,
        count: 1,
        notes: 1,
    }]
}

/// The report about [`NOTES`].
fn report() -> anyhow::Result<ImportReport> {
    let of_type = |note_type: &str, importable, skipped| TypeCount {
        note_type: note_type.to_owned(),
        importable,
        skipped,
    };
    Ok(ImportReport {
        source: ImportSource::Trilium,
        notes_in_export: 4,
        importable: 3,
        skipped: 1,
        skipped_by: vec![SkipCount {
            reason: ImportSkip::UnsupportedType,
            notes: 1,
        }],
        clones: 1,
        files: 0,
        unlinked_attachments: 0,
        copied_attachments: 0,
        unresolved_links: 0,
        kept_attributes: 0,
        record_mib: 0,
        by_type: vec![of_type("canvas", 0, 1), of_type("text", 3, 0)],
        labels: ReportedLabels::Shown {
            tags: vec![TagCandidate {
                name: "weather".to_owned().try_into()?,
                pages: 2,
                color: None,
            }],
        },
        warnings: warnings(),
    })
}

/// Imports into the workspace of a [`PageWorld`].
///
/// ```text
/// ready        the member's. It waits to be started
/// running      the admin's, into `closed`, where nobody else can look. One note is a page already
/// done         the owner's, into `team`, where everybody but the guest can look
/// ```
#[derive(Debug, Clone, Copy)]
pub struct ImportWorld {
    pub ready: ImportId,
    pub running: ImportId,
    /// The page that `running` puts everything under.
    pub root: PageId,
    pub done: ImportId,
    pub done_root: PageId,
}

impl ImportWorld {
    /// Makes the imports of a workspace that has none.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
    ) -> anyhow::Result<Self> {
        let imports = Imports::new(db, workspace);
        let import = async |by: &Actor, file_name: &str, space: TestSpace| {
            let tree = Tree::new(db, workspace).by(by);
            // No two pages here have the same title.
            let title = format!("Imported from {file_name}");
            let page_id = tree.page(space.top(), &title).await?;
            let parent = ParentRef::Page { page_id };
            let title = format!("Journal in {file_name}");
            let first = tree.page(parent, &title).await?;
            let import = imports.ready(by, file_name).await?;
            imports.start(import, page_id, first).await?;
            anyhow::Ok((import, page_id))
        };
        // Only one runs at a time.
        let (done, done_root) = import(&workspace.owner, "owner.zip", pages.team).await?;
        imports.finish(done).await?;
        let (running, root) = import(&workspace.admin, "admin.zip", pages.closed).await?;
        Ok(Self {
            ready: imports.ready(&workspace.member, "member.zip").await?,
            running,
            root,
            done,
            done_root,
        })
    }
}
