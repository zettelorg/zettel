//! What a copy of pages takes along, found out before it is made: reading what is on a thousand pages, and
//! making documents of it, takes too long for a transaction that everybody in the workspace waits for.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{AccessLevel, ApiErrorCode, FileId, PageId, SubpageCopy};

use super::{LivePage, PagePlace};
use crate::access::{as_reader, readable_cte};
use crate::body::{BodyRef, FirstBody, seed_bodies};
use crate::inbox::Begins;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, Refusal, Scope, body};

/// How many pages one call copies.
const MOST: usize = 1000;

/// How much their documents may take together.
const MOST_BYTES: i64 = 64 << 20;

impl Refusal {
    pub(crate) const TOO_MANY_PAGES: Self = Self::new(
        ApiErrorCode::Conflict,
        "this is more than 1,000 pages: copy a part of them",
    );

    pub(crate) const TOO_MUCH_TEXT: Self = Self::new(
        ApiErrorCode::Conflict,
        "there is more than 64 MiB on these pages: copy a part of them",
    );

    /// A copy without the text would look like one.
    pub(crate) const DAMAGED_SOURCE: Self = Self::new(
        ApiErrorCode::PageDamaged,
        "the text of one of these pages cannot be read, and has to be recovered first",
    );

    /// For pages that others go on adding, moving or restricting.
    pub const SOURCES_CHANGE: Self = Self::new(
        ApiErrorCode::Conflict,
        "the pages to copy change all the time: try again",
    );
}

/// The live pages below `$5` that the caller can read: those to copy, and those with a list that stands
/// alone, which are left out. Of what is below one that is left out, only such pages are returned, so that
/// the caller learns how many are missing.
const BELOW: &str = concat!(
    readable_cte!(),
    ", sub AS (
       SELECT $5::uuid AS id, NULL::uuid AS access_list_id, FALSE AS is_restricted, FALSE AS is_left_out
       UNION ALL
       SELECT c.id, c.access_list_id, l.id IS NOT NULL, s.is_left_out OR l.id IS NOT NULL
         FROM sub s
         JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id AND c.trashed_at IS NULL
         LEFT JOIN access_lists l
           ON l.workspace_id = $1 AND l.page_id = c.id AND l.inherits_from IS NULL
     )
     SELECT sub.id, sub.is_left_out FROM sub
      WHERE sub.access_list_id IN (SELECT id FROM readable)
        AND (sub.is_restricted OR NOT sub.is_left_out)"
);

#[derive(FromRow)]
struct BelowRow {
    id: Uuid,
    is_left_out: bool,
}

/// What a copy takes along from below the original.
#[derive(Debug, Default)]
pub(super) struct Below {
    pub(super) copied: Vec<PageId>,
    pub(super) skipped_restricted: usize,
}

async fn below(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    (source, subpages): (PageId, SubpageCopy),
) -> Result<Below, DbError> {
    match subpages {
        SubpageCopy::None => return Ok(Below::default()),
        SubpageCopy::All => {}
    }
    let rows = as_reader::<BelowRow>(BELOW, scope).bind(source.0);
    let rows = rows.fetch_all(conn).await?;
    let (left_out, copied): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| row.is_left_out);
    if copied.len() >= MOST {
        return Err(Refusal::TOO_MANY_PAGES.into());
    }
    Ok(Below {
        copied: copied.into_iter().map(|row| PageId(row.id)).collect(),
        skipped_restricted: left_out.len(),
    })
}

/// One page that is copied.
#[derive(Debug, Clone, Copy)]
pub struct CopySource {
    page: PageId,
    copy: PageId,
    /// `None` for a page that nobody has ever opened.
    body: Option<BodyRef>,
}

impl CopySource {
    #[must_use]
    pub fn page(&self) -> PageId {
        self.page
    }

    /// What there is to read. `None`: the copy begins empty.
    #[must_use]
    pub fn body(&self) -> Option<BodyRef> {
        self.body
    }
}

/// Which pages are copied, and what the copies are called. Only [`Db::plan_copy`] makes one, for somebody who
/// can read all of them. When the copy is made, it has to be true still.
#[derive(Debug, Clone)]
pub struct CopyPlan {
    root: PageId,
    subpages: SubpageCopy,
    /// The original is the first.
    sources: Vec<CopySource>,
}

/// A file on one of the pages, and what it is called on the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopiedFile {
    page: PageId,
    file: FileId,
    copy: FileId,
}

impl CopiedFile {
    /// The page that the original is on.
    #[must_use]
    pub fn page(&self) -> PageId {
        self.page
    }

    #[must_use]
    pub fn file(&self) -> FileId {
        self.file
    }

    #[must_use]
    pub fn copy(&self) -> FileId {
        self.copy
    }
}

/// What goes on the copies.
#[derive(Debug, Default)]
pub struct CopiedText {
    /// By the page that it is a copy of. There has to be one for each source with a body.
    pub bodies: BTreeMap<PageId, FirstBody>,
    pub files: Vec<CopiedFile>,
}

#[derive(FromRow)]
struct BodyRow {
    page_id: Uuid,
    is_damaged: bool,
    bytes: i64,
}

impl CopyPlan {
    #[must_use]
    pub fn sources(&self) -> &[CopySource] {
        &self.sources
    }

    /// Each page and its copy.
    #[must_use]
    pub fn pages(&self) -> BTreeMap<PageId, PageId> {
        let sources = self.sources.iter();
        sources.map(|source| (source.page, source.copy)).collect()
    }

    pub(super) fn root(&self) -> PageId {
        self.root
    }

    pub(super) fn copy_of_root(&self) -> Result<PageId, DbError> {
        let root = self.sources.first().map(|source| source.copy);
        root.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a copy of nothing")))
    }

    /// The pages below the original, each with its copy.
    pub(super) fn below(&self) -> &[CopySource] {
        self.sources.get(1..).unwrap_or_default()
    }

    /// What is left out now, if the same pages are there to copy as when the plan was made.
    pub(super) async fn still_holds(
        &self,
        tx: &mut WorkspaceTx,
        source: &LivePage,
    ) -> Result<Option<Below>, DbError> {
        source.belongs_to(tx)?;
        let scope = tx.scope().clone();
        let now = below(tx.conn(), &scope, (self.root, self.subpages)).await?;
        let planned: BTreeSet<PageId> = self.below().iter().map(|it| it.page).collect();
        let is_same = planned == now.copied.iter().copied().collect();
        Ok(is_same.then_some(now))
    }

    /// Puts text, previews and files on the copies, which are there already. `false`: a file is gone.
    pub(super) async fn fill(
        &self,
        tx: &mut WorkspaceTx,
        writer: Option<&body::Writer>,
        text: &CopiedText,
    ) -> Result<bool, DbError> {
        let missing = || DbError::Internal(anyhow::anyhow!("a copy would lack its text"));
        let mut bodies = Vec::new();
        for source in self.sources.iter().filter(|source| source.body.is_some()) {
            let body = text.bodies.get(&source.page).ok_or_else(missing)?;
            bodies.push((source.copy, body));
        }
        if !bodies.is_empty() {
            seed_bodies(tx, writer.ok_or_else(missing)?, Begins::Brought, &bodies).await?;
        }
        self.put_previews(tx).await?;
        self.put_files(tx, &text.files).await
    }

    /// The copies show what the originals do of the links that they have in their own text, which is stored by now,
    /// and share the pictures as they do the bytes of files. Nothing is fetched for them.
    ///
    /// The rows of the originals are locked: whatever stores the text of a page removes previews without the lock
    /// of the workspace, and a picture goes with the last preview that has it.
    async fn put_previews(&self, tx: &mut WorkspaceTx) -> Result<(), DbError> {
        let pages = self.pages();
        sqlx::query(
            "INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state, asked_by, asked_at,
                                        fetched_at, host, title, description, picture_id)
             SELECT $1, uuidv7(), page.copy, p.href, p.href_sha256, 'ready', $4, p.asked_at,
                    p.fetched_at, p.host, p.title, p.description, p.picture_id
               FROM unnest($2::uuid[], $3::uuid[]) AS page (id, copy)
               JOIN link_previews p ON p.workspace_id = $1 AND p.page_id = page.id
               JOIN page_projection text ON text.workspace_id = $1 AND text.page_id = page.copy
              WHERE p.fetched_at IS NOT NULL AND p.href_sha256 = ANY (text.web_links)
              ORDER BY p.id FOR UPDATE OF p",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(pages.keys().map(|page| page.0).collect::<Vec<_>>())
        .bind(pages.values().map(|copy| copy.0).collect::<Vec<_>>())
        .bind(tx.scope().user_id().0)
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    /// The copies share the bytes, so they take no room, and no page gets more files than its original has.
    async fn put_files(&self, tx: &mut WorkspaceTx, files: &[CopiedFile]) -> Result<bool, DbError> {
        if files.is_empty() {
            return Ok(true);
        }
        let pages = self.pages();
        let column = |of: fn(&CopiedFile) -> Uuid| files.iter().map(of).collect::<Vec<_>>();
        let made = sqlx::query(
            "INSERT INTO files (workspace_id, id, page_id, blob_id, name, created_by)
             SELECT $1, copy.id, page.copy, f.blob_id, f.name, $7
               FROM unnest($2::uuid[], $3::uuid[], $4::uuid[]) AS copy (id, source, page_id)
               JOIN unnest($5::uuid[], $6::uuid[]) AS page (id, copy) ON page.id = copy.page_id
               JOIN files f ON f.workspace_id = $1 AND f.id = copy.source AND f.page_id = page.id
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = 'ready'",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(column(|it| it.copy.0))
        .bind(column(|it| it.file.0))
        .bind(column(|it| it.page.0))
        .bind(pages.keys().map(|page| page.0).collect::<Vec<_>>())
        .bind(pages.values().map(|copy| copy.0).collect::<Vec<_>>())
        .bind(tx.scope().user_id().0)
        .execute(tx.conn())
        .await?;
        Ok(usize::try_from(made.rows_affected()).ok() == Some(files.len()))
    }
}

impl Db {
    /// Finds out what a copy of a page takes along: alone, or with those below it that the caller can read
    /// and that do not stand alone.
    ///
    /// # Errors
    ///
    /// As for [`Db::page_access`]; `page_trashed`; `conflict` for more than 1,000 pages or 64 MiB, and
    /// `page_damaged` if what is on one of them cannot be read. Otherwise fails if a query fails.
    pub async fn plan_copy(
        &self,
        scope: &Scope,
        page: PageId,
        subpages: SubpageCopy,
    ) -> Result<CopyPlan, DbError> {
        let access = self.page_access(scope, page, AccessLevel::View).await?;
        match access.place() {
            PagePlace::Live => {}
            PagePlace::InTrash => return Err(Refusal::PAGE_TRASHED.into()),
        }
        let below = below(&self.pool, scope, (page, subpages)).await?;
        let pages: Vec<PageId> = [page].into_iter().chain(below.copied).collect();
        let edited = self.edited(scope, &pages).await?;
        let sources = pages.into_iter().map(|page| CopySource {
            page,
            copy: PageId::generate(),
            body: (edited.contains(&page)).then(|| BodyRef::found(scope, page)),
        });
        Ok(CopyPlan {
            root: page,
            subpages,
            sources: sources.collect(),
        })
    }

    /// Those of these pages that have a document, if all of them can be copied.
    async fn edited(&self, scope: &Scope, pages: &[PageId]) -> Result<BTreeSet<PageId>, DbError> {
        let ids: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
        let bodies: Vec<BodyRow> = sqlx::query_as(
            "SELECT d.page_id, d.damage IS NOT NULL AS is_damaged,
                    octet_length(d.snapshot) + COALESCE((
                        SELECT sum(octet_length(u.data)) FROM page_doc_update u
                         WHERE u.workspace_id = $1 AND u.page_id = d.page_id
                           AND u.generation = d.generation AND u.seq > d.snapshot_seq), 0) AS bytes
               FROM page_doc d WHERE d.workspace_id = $1 AND d.page_id = ANY($2)
             UNION ALL
             SELECT made.page_id, TRUE, 0
               FROM (SELECT page_id FROM page_projection WHERE workspace_id = $1 AND page_id = ANY($2)
                     UNION
                     SELECT page_id FROM page_revision WHERE workspace_id = $1 AND page_id = ANY($2)) AS made
              WHERE NOT EXISTS (SELECT 1 FROM page_doc d
                                 WHERE d.workspace_id = $1 AND d.page_id = made.page_id)",
        )
        .bind(scope.workspace_id().0)
        .bind(ids)
        .fetch_all(&self.pool)
        .await?;
        if bodies.iter().any(|body| body.is_damaged) {
            return Err(Refusal::DAMAGED_SOURCE.into());
        }
        if bodies.iter().map(|body| body.bytes).sum::<i64>() > MOST_BYTES {
            return Err(Refusal::TOO_MUCH_TEXT.into());
        }
        Ok(bodies.iter().map(|body| PageId(body.page_id)).collect())
    }

    /// Which of the files that are named on the pages of a plan are really there, with new names for them. A
    /// page can name a file of another one, which nobody sees there, and which is not copied.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn files_to_copy(
        &self,
        scope: &Scope,
        plan: &CopyPlan,
        named: &[(PageId, FileId)],
    ) -> Result<Vec<CopiedFile>, DbError> {
        let pages = plan.pages();
        let named = named.iter().filter(|(page, _)| pages.contains_key(page));
        let (pages, files): (Vec<Uuid>, Vec<Uuid>) =
            named.map(|(page, file)| (page.0, file.0)).unzip();
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let found: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT f.page_id, f.id FROM unnest($2::uuid[], $3::uuid[]) AS named (page_id, id)
               JOIN files f ON f.workspace_id = $1 AND f.id = named.id AND f.page_id = named.page_id
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = 'ready'",
        )
        .bind(scope.workspace_id().0)
        .bind(pages)
        .bind(files)
        .fetch_all(&self.pool)
        .await?;
        let copied = found.into_iter().map(|(page, file)| CopiedFile {
            page: PageId(page),
            file: FileId(file),
            copy: FileId::generate(),
        });
        Ok(copied.collect())
    }
}
