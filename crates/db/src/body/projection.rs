//! What search, backlinks and plain reads use of a page.

use std::sync::Arc;

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{AccessListId, Block, BodyPoint, UserId};
use zettel_collab::Position;
use zettel_doc::blocks::SearchText;

use super::column::{generation_column, point, seq_column};
use super::json::{ContentColumns, read_blocks};
use super::open::{FIRST, unwritten};
use super::within::Within;
use super::{BodyRef, Writer};
use crate::codec::decode;
use crate::comments::store_standing;
use crate::inbox::{Since, store_mentions};
use crate::steps::in_time;
use crate::write::ApartTx;
use crate::{Db, DbError, PageSet, WorkspaceSignal};

/// Which code made a projection. Raise it whenever the same document would give other blocks or another
/// text, or something else is stored of it, and the server makes all of them again.
pub const PROJECTOR_VERSION: i16 = 3;

/// The content of a page, in the two forms that are stored. Making it takes a while for a large page, and
/// cloning it does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContent(Arc<Content>);

#[derive(Debug, PartialEq, Eq)]
struct Content {
    blocks: Vec<Block>,
    text: SearchText,
}

impl PageContent {
    #[must_use]
    pub fn new(blocks: Vec<Block>) -> Self {
        Self(Arc::new(Content {
            text: SearchText::of(&blocks),
            blocks,
        }))
    }

    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.0.blocks
    }

    #[must_use]
    pub fn text(&self) -> &SearchText {
        &self.0.text
    }
}

/// The content of a page at one stored entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    pub at: Position,
    pub content: PageContent,
}

/// What differs from the content that was stored before.
#[derive(Debug, FromRow)]
pub(super) struct Changes {
    pub(super) blocks: bool,
    text: bool,
    /// How many previews went with their links.
    previews_gone: i64,
    /// Whether a comment thread stands otherwise than before ([`store_standing`]).
    #[sqlx(skip)]
    threads: bool,
    /// The content that was there: its generation and its last entry.
    from_generation: i32,
    from_seq: i64,
    /// Whose inbox shows something else now ([`store_mentions`]).
    #[sqlx(skip)]
    pub(super) inboxes: Vec<UserId>,
}

/// When the browsers that show a page hear that its content is another one.
#[derive(Debug, Clone, Copy)]
pub(super) enum Hears {
    /// Never: it is the same.
    Nothing,
    /// Unless they were told of the page within the last minute (`told.rs`).
    InTurn(LockedPage),
    /// Now, whenever they were told last: the words of a comment thread are there, or gone, and nothing else says so
    /// to whoever reads the threads. It takes somebody who comments, or who deletes such words, so it is rare.
    AtOnce(LockedPage),
}

impl Changes {
    fn heard(&self, page: LockedPage) -> Hears {
        match self {
            Self { threads: true, .. } => Hears::AtOnce(page),
            Self { blocks: true, .. } => Hears::InTurn(page),
            Self { .. } => Hears::Nothing,
        }
    }
}

/// A page whose row is locked, so that no two make something from its content at the same time.
#[derive(Debug, Clone, Copy, FromRow)]
pub(super) struct LockedPage {
    access_list_id: Uuid,
    is_in_trash: bool,
}

/// `None` if the page is gone.
pub(super) async fn lock_page(
    conn: &mut PgConnection,
    body: &BodyRef,
) -> Result<Option<LockedPage>, DbError> {
    let page = sqlx::query_as(
        "SELECT access_list_id, trashed_at IS NOT NULL AS is_in_trash FROM pages
          WHERE workspace_id = $1 AND id = $2 FOR NO KEY UPDATE",
    );
    let page = page.bind(body.workspace.0).bind(body.page.0);
    Ok(page.fetch_optional(conn).await?)
}

/// Stores blocks, text and links, which comment threads stand on words of this content
/// (`comments/standing.rs`), and whom it mentions (`inbox/mentions.rs`). `None` if what is there is as new or newer; the page's row has to be locked. A
/// page without a projection counts as empty.
///
/// **A preview goes with its link.** The previews of links that the text had before and has no more are removed
/// here, in the statement that stores which links it has now. This is the one place that stores the text of a
/// page that was there before, so no preview outlives its link: see `previews/life.rs`.
pub(super) async fn store_content(
    conn: &mut PgConnection,
    (body, at): (&BodyRef, Position),
    content: &PageContent,
    columns: ContentColumns,
) -> Result<Option<Changes>, DbError> {
    // Of two versions of the server the one that runs now is right, also after going back to an older one.
    let changes: Option<Changes> = sqlx::query_as(
        "WITH old AS (
           SELECT blocks, search_text, web_links, generation, seq FROM page_projection WHERE workspace_id = $1 AND page_id = $2
         ), stored AS (
           INSERT INTO page_projection AS p (workspace_id, page_id, generation, seq, writer,
                                             projector_version, blocks, search_text, web_links)
           VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8, $9)
           ON CONFLICT (workspace_id, page_id) DO UPDATE
              SET generation = EXCLUDED.generation, seq = EXCLUDED.seq, writer = EXCLUDED.writer,
                  projector_version = EXCLUDED.projector_version, blocks = EXCLUDED.blocks,
                  search_text = EXCLUDED.search_text, web_links = EXCLUDED.web_links, projected_at = now()
            WHERE (p.generation, p.seq) < (EXCLUDED.generation, EXCLUDED.seq)
               OR ((p.generation, p.seq) = (EXCLUDED.generation, EXCLUDED.seq)
                   AND p.projector_version <> EXCLUDED.projector_version)
           RETURNING blocks, search_text
         ), gone AS (
           DELETE FROM link_previews v USING stored, old
            WHERE v.workspace_id = $1 AND v.page_id = $2
              AND v.href_sha256 = ANY (old.web_links) AND v.href_sha256 <> ALL ($9)
           RETURNING v.id
         ) SELECT stored.blocks <> COALESCE(old.blocks, '[]') AS blocks,
                  stored.search_text <> COALESCE(old.search_text, '') AS text,
                  (SELECT count(*) FROM gone) AS previews_gone,
                  COALESCE(old.generation, 0) AS from_generation, COALESCE(old.seq, 0) AS from_seq
             FROM stored LEFT JOIN old ON TRUE",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(at.generation)?)
    .bind(seq_column(at.seq))
    .bind(at.writer.0)
    .bind(PROJECTOR_VERSION)
    .bind(columns.blocks)
    .bind(content.text().to_stored())
    .bind(columns.web_links)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(mut changes) = changes else {
        return Ok(None);
    };
    store_links(conn, body, columns.links).await?;
    changes.threads = store_standing(conn, (body, at), columns.standing).await?;
    let since = Since {
        from: (changes.from_generation, changes.from_seq),
        to: at,
    };
    changes.inboxes = store_mentions(conn, body, since, &columns.mentions).await?;
    Ok(Some(changes))
}

/// Stores which pages this one names. One in another workspace, or that is gone, is left out.
async fn store_links(
    conn: &mut PgConnection,
    body: &BodyRef,
    targets: Vec<Uuid>,
) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM page_link
          WHERE workspace_id = $1 AND source_page_id = $2 AND target_page_id <> ALL ($3)",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(&targets)
    .execute(&mut *conn)
    .await?;
    if targets.is_empty() {
        return Ok(());
    }
    // This holds the lock of its own page, so it waits for no other: whoever deletes a tree of pages has
    // locked some of them and waits for the next. Then all of this is done again later.
    sqlx::query(
        "INSERT INTO page_link (workspace_id, source_page_id, target_page_id)
         SELECT $1, $2, target.id FROM (
                SELECT p.id FROM pages p
                 WHERE p.workspace_id = $1 AND p.id = ANY ($3)
                   AND NOT EXISTS (SELECT 1 FROM page_link l
                                    WHERE l.workspace_id = $1 AND l.source_page_id = $2
                                      AND l.target_page_id = p.id)
                   FOR KEY SHARE OF p NOWAIT) AS target",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(&targets)
    .execute(conn)
    .await?;
    Ok(())
}

/// Moves the date of the page to the last edit in its content, and never back, writes down whose edit that was, and tells the search index
/// that its copy is old. The trigger on the table would not notice an edit from before the page was renamed,
/// because the date is a later one already.
///
/// The last edit is the last entry that somebody wrote. What the server wrote by itself after it, such as text that it
/// put back or the mark of a comment, is content and no edit: it moves neither the date nor the name.
pub(super) async fn date_page(
    conn: &mut PgConnection,
    body: &BodyRef,
    at: Position,
    changes: &Changes,
) -> Result<(), DbError> {
    if !changes.blocks && !changes.text {
        return Ok(());
    }
    sqlx::query(
        "UPDATE pages p
            SET updated_at = CASE WHEN $5 THEN GREATEST(p.updated_at, last.edited_at) ELSE p.updated_at END,
                edited_by = CASE WHEN last.counts THEN last.author_id ELSE p.edited_by END,
                edited_via = CASE WHEN last.counts THEN last.via ELSE p.edited_via END,
                edited_token = CASE WHEN last.counts THEN last.token_name ELSE p.edited_token END,
                search_version = CASE WHEN $6 THEN gen_random_uuid() ELSE p.search_version END
           FROM (SELECT o.id, person.*,
                        -- Not if somebody has renamed the page since, or nobody but the server has written in it.
                        $5 AND person.author_id IS NOT NULL AND person.edited_at >= o.updated_at AS counts
                   FROM pages o
                   LEFT JOIN LATERAL (
                        SELECT u.author_id, u.via, u.token_name, u.created_at AS edited_at FROM page_doc_update u
                         WHERE u.workspace_id = $1 AND u.page_id = $2 AND u.generation = $3 AND u.seq <= $4
                           AND u.author_id IS NOT NULL
                         ORDER BY u.seq DESC LIMIT 1) person ON TRUE
                  WHERE o.workspace_id = $1 AND o.id = $2) last
          WHERE p.workspace_id = $1 AND p.id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(at.generation)?)
    .bind(seq_column(at.seq))
    .bind(changes.blocks)
    .bind(changes.text)
    .execute(conn)
    .await?;
    Ok(())
}

impl LockedPage {
    /// For browsers. Pages in the trash are in no list that they show.
    fn signal(self, body: &BodyRef) -> Option<WorkspaceSignal> {
        (!self.is_in_trash).then(|| self.changed(body))
    }

    pub(super) fn changed(self, body: &BodyRef) -> WorkspaceSignal {
        let list = AccessListId(self.access_list_id);
        WorkspaceSignal::Pages(PageSet::Changed {
            before: list,
            after: list,
            page_ids: vec![body.page],
        })
    }
}

impl Db {
    /// Stores the content of a page and its links to other pages. `false`: this one, or a newer one, is
    /// there already, or the page is gone.
    ///
    /// If the blocks differ from those stored, `pages.updated_at` becomes the time of the last edit in them,
    /// and never goes back, and `edited_by` whoever made it. If the text differs, the page gets a new `search_version` as well: the trigger
    /// would miss an edit from before the page was renamed. Every projection that changed something is
    /// announced as [`BodyProjected`](crate::WorkspaceSignal::BodyProjected), and as
    /// [`Pages`](crate::WorkspaceSignal::Pages) at most once a minute for a page, but at once if a comment thread got
    /// its words by it or lost them.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest. [`DbError::Unavailable`] also means that a page
    /// it links to is being changed.
    pub async fn store_projection(
        &self,
        writer: &Writer,
        body: &BodyRef,
        projection: &Projection,
    ) -> Result<bool, DbError> {
        let stored = in_time(async {
            let Projection { at, content } = projection;
            let columns = ContentColumns::of(content).await?;
            let mut tx = self.write_apart(body.workspace).await?;
            writer.hold(tx.conn()).await?;
            let Some(page) = lock_page(tx.conn(), body).await? else {
                return Ok(false);
            };
            let stored = store_content(tx.conn(), (body, *at), content, columns).await?;
            let Some(changes) = stored else {
                return Ok(false);
            };
            date_page(tx.conn(), body, *at, &changes).await?;
            if changes.blocks || changes.text {
                tx.signal(WorkspaceSignal::BodyProjected(body.page));
            }
            let heard = changes.heard(page);
            if !changes.inboxes.is_empty() {
                tx.signal(WorkspaceSignal::InboxChanged(changes.inboxes));
            }
            self.commit_and_tell(tx, body, heard).await?;
            if changes.previews_gone > 0 {
                // The pictures that they had.
                self.dropped.notify_one();
            }
            Ok(true)
        });
        let is_new = stored.await?;
        // Also if it was there already. After the commit has said that the index has to read it.
        self.hub.moves.text_is_stored(body, projection.at);
        Ok(is_new)
    }

    /// Commits, and tells browsers as well that the page is to be read again, as far as they hear of it.
    pub(super) async fn commit_and_tell(
        &self,
        mut tx: ApartTx,
        body: &BodyRef,
        hears: Hears,
    ) -> Result<(), DbError> {
        let signal = match hears {
            Hears::AtOnce(page) => page.signal(body),
            Hears::InTurn(page) if self.told.is_due(body.page) => page.signal(body),
            Hears::InTurn(_) | Hears::Nothing => None,
        };
        let is_told = signal.is_some();
        if let Some(signal) = signal {
            tx.signal(signal);
        }
        tx.commit().await?;
        if is_told {
            self.told.note(body.page);
        }
        Ok(())
    }

    /// The content of a page, if the projection is of the last entry that is stored and by this version.
    /// Otherwise the body itself has to be read. A page that was never opened is empty.
    ///
    /// `most` is how many bytes of JSON the caller has memory for: of a longer content they learn how long it is, and
    /// nothing of it leaves the database.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn projected_body(
        &self,
        body: &BodyRef,
        most: usize,
    ) -> Result<Option<Within<ProjectedBody>>, DbError> {
        let row: Option<ProjectedRow> = sqlx::query_as(
            "SELECT CASE WHEN d.page_id IS NOT NULL THEN TRUE ELSE
                      EXISTS (SELECT 1 FROM page_projection
                               WHERE workspace_id = g.workspace_id AND page_id = g.id)
                      OR EXISTS (SELECT 1 FROM page_revision
                                  WHERE workspace_id = g.workspace_id AND page_id = g.id)
                    END AS is_opened, p.generation, p.seq, p.writer,
                    octet_length(written.json)::bigint AS bytes,
                    CASE WHEN octet_length(written.json) <= $4::bigint THEN written.json END AS blocks
               FROM pages g
               LEFT JOIN page_doc d ON d.workspace_id = g.workspace_id AND d.page_id = g.id
               LEFT JOIN page_projection p
                      ON p.workspace_id = g.workspace_id AND p.page_id = g.id
                     AND d.damage IS NULL AND p.generation = d.generation AND p.projector_version = $3
                     AND p.seq = GREATEST(d.snapshot_seq, (
                         SELECT max(u.seq) FROM page_doc_update u
                          WHERE u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                            AND u.generation = d.generation))
               -- `OFFSET 0`: it is written out once, and not at each place that names it.
               LEFT JOIN LATERAL (SELECT p.blocks::text AS json OFFSET 0) written ON TRUE
              WHERE g.workspace_id = $1 AND g.id = $2",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(PROJECTOR_VERSION)
        .bind(i64::try_from(most).unwrap_or(i64::MAX))
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some(row) => row.found(body),
            None => Ok(None),
        }
    }
}

/// The blocks of a page as they are stored. Reading them takes far more memory than this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectedBody {
    pub at: BodyPoint,
    json: String,
}

impl ProjectedBody {
    #[must_use]
    pub fn json(&self) -> &str {
        &self.json
    }

    /// # Errors
    ///
    /// Fails if this version cannot read them.
    pub async fn blocks(self) -> Result<Vec<Block>, DbError> {
        read_blocks(self.json).await
    }
}

#[derive(FromRow)]
struct ProjectedRow {
    /// Or was once, and its document is lost.
    is_opened: bool,
    generation: Option<i32>,
    seq: Option<i64>,
    writer: Option<Uuid>,
    bytes: Option<i64>,
    /// `None` also if they are longer than was asked for.
    blocks: Option<String>,
}

impl ProjectedRow {
    fn found(self, body: &BodyRef) -> Result<Option<Within<ProjectedBody>>, DbError> {
        if !self.is_opened {
            return Ok(Some(Within::Whole(ProjectedBody {
                at: Position::new(FIRST, unwritten(body.page)).into(),
                json: "[]".to_owned(),
            })));
        }
        let (Some(generation), Some(seq), Some(writer), Some(bytes)) =
            (self.generation, self.seq, self.writer, self.bytes)
        else {
            return Ok(None);
        };
        let Some(json) = self.blocks else {
            return Ok(Some(Within::Longer(decode(bytes)?)));
        };
        let at = point(generation, seq, writer)?;
        Ok(Some(Within::Whole(ProjectedBody { at, json })))
    }
}
