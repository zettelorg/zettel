//! Giving a page a new document.

use sqlx::{Connection as _, FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{AccessLevel, PageId, UserId};
use zettel_collab::{Generation, LogEntry, LogSeq, Position, StartOverReason};
use zettel_doc::engine::Snapshot;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation, generation_column, seq_column};
use super::json::ContentColumns;
use super::projection::{Hears, LockedPage, date_page, lock_page, store_content};
use super::revisions::store_revision;
use super::{BodyRef, NewRevision, PageContent, Writer, notes};
use crate::codec::decode;
use crate::error::is_corrupted;
use crate::steps::in_time;
use crate::write::retry;
use crate::{Db, DbError, Scope, WorkspaceSignal};

/// The first document of a page, or of a new generation, and what is in it.
#[derive(Debug, Clone)]
pub struct NewBody {
    pub snapshot: Snapshot,
    pub content: PageContent,
}

/// Why the room of a page asks for a new document, and which state it takes the place of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restart {
    pub reason: StartOverReason,
    /// The last entry.
    pub from: Position,
}

/// Which document cannot be read any more, and what is kept of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pub damaged: Generation,
    /// The last content that can still be read, see [`Db::last_good`], if there is any. It stays as a version of
    /// the page, whatever that begins again with: what it was made from may be overwritten now.
    pub kept: Option<NewRevision>,
}

/// Which document a new one takes the place of.
#[derive(Debug)]
enum Old<'a> {
    /// The one that ends with this entry.
    Whole { last: Position },
    /// One that cannot be read. What is stored of it is kept, its log too.
    Damaged {
        generation: Generation,
        kept: Option<(&'a NewRevision, ContentColumns)>,
    },
}

/// A page with a new document.
struct Replaced {
    at: Position,
    page: LockedPage,
    /// Whose inbox shows something else now.
    inboxes: Vec<UserId>,
}

/// The document that is stored now, with its row locked.
#[derive(FromRow)]
struct CurrentRow {
    generation: i32,
    snapshot_seq: i64,
    snapshot_writer: Uuid,
    is_damaged: bool,
}

impl Db {
    /// Stores a new document under the next generation, with its projection, and announces it. Returns its
    /// first position, or `None` if the page is not in the state that `restart` names any more, or text
    /// waits to be put back on it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn start_over(
        &self,
        writer: &Writer,
        body: &BodyRef,
        restart: Restart,
        new: &NewBody,
    ) -> Result<Option<Position>, DbError> {
        in_time(async {
            let columns = ContentColumns::of(&new.content).await?;
            let mut tx = self.write_apart(body.workspace).await?;
            let old = Old::Whole { last: restart.from };
            let replaced = replace(tx.conn(), (writer, body, old), new, columns).await?;
            let Some(Replaced { at, page, inboxes }) = replaced else {
                tx.undo().await;
                return Ok(None);
            };
            tracing::info!(page = %body.page.0, reason = ?restart.reason, "a page starts over");
            tx.signal(WorkspaceSignal::BodyProjected(body.page));
            if !inboxes.is_empty() {
                tx.signal(WorkspaceSignal::InboxChanged(inboxes));
            }
            self.commit_and_tell(tx, body, Hears::InTurn(page)).await?;
            self.hub.moves.text_is_stored(body, at);
            Ok(Some(at))
        })
        .await
    }

    /// Gives a page whose document cannot be read a new one, because somebody has decided so. What is stored
    /// of the old one is kept, its log too, and so is `recovery.kept`. Text that waits to be put back goes along to the new one,
    /// whose room does that. `None`: the page does not have this damaged document any more.
    ///
    /// It is a change like any other of a page: it takes the right to edit.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. Otherwise fails if a query fails, or
    /// `writer` is not the newest.
    pub async fn recover_body(
        &self,
        writer: &Writer,
        scope: &Scope,
        page: PageId,
        recovery: &Recovery,
        new: &NewBody,
    ) -> Result<Option<Position>, DbError> {
        in_time(retry(|| async {
            let columns = ContentColumns::of(&new.content).await?;
            let kept = match &recovery.kept {
                Some(kept) => Some((kept, ContentColumns::of(&kept.content).await?)),
                None => None,
            };
            let mut tx = self.write_in(scope).await?;
            tx.live_page(page, AccessLevel::Edit).await?;
            let body = BodyRef {
                workspace: scope.workspace_id(),
                page,
            };
            let old = Old::Damaged {
                generation: recovery.damaged,
                kept,
            };
            let replaced = replace(tx.conn(), (writer, &body, old), new, columns).await?;
            let Some(Replaced { at, page, inboxes }) = replaced else {
                tx.undo().await;
                return Ok(None);
            };
            tx.signal(WorkspaceSignal::BodyProjected(body.page));
            if !inboxes.is_empty() {
                tx.signal(WorkspaceSignal::InboxChanged(inboxes));
            }
            tx.signal(page.changed(&body));
            tx.commit().await?;
            self.hub.moves.text_is_stored(&body, at);
            Ok(Some(at))
        }))
        .await
    }
}

/// `None`: the page is gone, or not in that state any more.
async fn replace(
    conn: &mut PgConnection,
    (writer, body, old): (&Writer, &BodyRef, Old<'_>),
    new: &NewBody,
    columns: ContentColumns,
) -> Result<Option<Replaced>, DbError> {
    writer.hold(conn).await?;
    let Some(page) = lock_page(conn, body).await? else {
        return Ok(None);
    };
    let Some(current) = current(conn, body).await? else {
        return Ok(None);
    };
    if !current.is(conn, body, &old).await? {
        return Ok(None);
    }
    let next = current.generation + 1;
    match old {
        Old::Whole { .. } => {}
        Old::Damaged { kept, .. } => {
            if let Some((revision, columns)) = kept {
                store_revision(conn, body, revision, columns).await?;
            }
            keep_damaged(conn, body).await?;
            notes::carry_over(conn, (body, current.generation, next)).await?;
        }
    }
    let at = replace_document(conn, (writer, body, next), new).await?;
    let stored = store_content(conn, (body, at), &new.content, columns).await?;
    let inboxes = match stored {
        Some(changes) => {
            date_page(conn, body, at, &changes).await?;
            changes.inboxes
        }
        None => Vec::new(),
    };
    Ok(Some(Replaced { at, page, inboxes }))
}

/// Waits for a save that is being stored.
async fn current(conn: &mut PgConnection, body: &BodyRef) -> Result<Option<CurrentRow>, DbError> {
    let current = sqlx::query_as(
        "SELECT generation, snapshot_seq, snapshot_writer, damage IS NOT NULL AS is_damaged
           FROM page_doc WHERE workspace_id = $1 AND page_id = $2 FOR NO KEY UPDATE",
    );
    let current = current.bind(body.workspace.0).bind(body.page.0);
    Ok(current.fetch_optional(conn).await?)
}

impl CurrentRow {
    /// Whether this is the state that the new document was made from.
    async fn is(
        &self,
        conn: &mut PgConnection,
        body: &BodyRef,
        old: &Old<'_>,
    ) -> Result<bool, DbError> {
        let from = match old {
            Old::Damaged { generation, .. } => {
                return Ok(self.is_damaged && self.generation == generation_column(*generation)?);
            }
            Old::Whole { last } => *last,
        };
        if self.is_damaged || self.generation != generation_column(from.generation)? {
            return Ok(false);
        }
        // Read after the lock was taken, so an entry that was saved while this waited is among them.
        let (last, has_notes): (Option<(i64, Uuid)>, bool) = (
            sqlx::query_as(
                "SELECT seq, writer FROM page_doc_update
                  WHERE workspace_id = $1 AND page_id = $2 AND generation = $3
                  ORDER BY seq DESC LIMIT 1",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .bind(self.generation)
            .fetch_optional(&mut *conn)
            .await?,
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM page_doc_unseen
                  WHERE workspace_id = $1 AND page_id = $2 AND generation = $3)",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .bind(self.generation)
            .fetch_one(conn)
            .await?,
        );
        let snapshot = (self.snapshot_seq, self.snapshot_writer);
        let last = last.filter(|(seq, _)| *seq > self.snapshot_seq);
        let from = (seq_column(from.seq), from.writer.0);
        Ok(!has_notes && last.unwrap_or(snapshot) == from)
    }
}

/// Keeps what is stored of a document that cannot be read. Its log rows stay where they are, whatever their
/// age.
async fn keep_damaged(conn: &mut PgConnection, body: &BodyRef) -> Result<(), DbError> {
    let mut attempt = conn.begin().await?;
    let kept = sqlx::query(
        "INSERT INTO page_doc_damaged (workspace_id, page_id, generation, snapshot, snapshot_seq, damage)
         SELECT workspace_id, page_id, generation, snapshot, snapshot_seq, damage
           FROM page_doc WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .execute(&mut *attempt)
    .await;
    match kept {
        Ok(_) => return Ok(attempt.commit().await?),
        Err(error) if is_corrupted(&error) => attempt.rollback().await?,
        Err(error) => return Err(error.into()),
    }
    // Postgres has lost the snapshot itself, and the page has to be recovered all the same.
    sqlx::query(
        "INSERT INTO page_doc_damaged (workspace_id, page_id, generation, snapshot, snapshot_seq, damage)
         SELECT workspace_id, page_id, generation, '', snapshot_seq, damage
           FROM page_doc WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .execute(conn)
    .await?;
    Ok(())
}

async fn replace_document(
    conn: &mut PgConnection,
    (writer, body, next): (&Writer, &BodyRef, i32),
    new: &NewBody,
) -> Result<Position, DbError> {
    let start = LogEntry {
        seq: LogSeq::START,
        writer: writer.epoch(),
    };
    sqlx::query(
        "UPDATE page_doc
            SET generation = $3, snapshot = $4, snapshot_seq = 0, snapshot_writer = $5,
                schema_version = $6, damage = NULL
          WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(next)
    .bind(new.snapshot.as_bytes())
    .bind(start.writer.0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .execute(conn)
    .await?;
    Ok(Position::new(generation(next)?, start))
}
