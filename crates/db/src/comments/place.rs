//! Starting a thread about words of a page.
//!
//! Such a thread is in two places: its rows are here, written under the lock of the workspace, and the mark on
//! its words is in the text of the page, which the page's room makes and stores together with what people type.
//! No transaction holds both. So the thread is made in two steps that count as one change:
//!
//! 1. [`Db::place_thread`] writes the thread with its first comment, and whom to tell of it, as one that is
//!    **not there yet**: nobody reads it, answers in it or hears of it (`there!` in `read.rs`), and what
//!    there is to announce is held back. This step has no name of its own.
//! 2. The room marks the words, and the transaction that stores the mark makes the thread be there
//!    ([`confirm_marks`]), with the one statement that can, and stores the name of the change with it. So
//!    **a thread about words is there exactly if its mark was stored**, whatever becomes of the server, of the
//!    database or of whoever asked in between.
//!
//! What step 1 leaves behind when step 2 never comes is taken away: at once by [`Db::withdraw_thread`] if the
//! room has refused the mark, and otherwise by [`Db::clean_up`] once the server that wrote it is no more, and
//! with it every room that could still store the mark.

use sqlx::PgConnection;
use zettel_api::{
    AccessLevel, BodyPoint, CommentBody, PageId, Thread, ThreadAnchor, ThreadId, WorkspaceId,
};
use zettel_collab::{BodyId, LogSeq, ThreadMark};

use super::read::{Said, not_there, people_of, thread_of, unplaced_thread};
use super::told::{Written, tell_people};
use super::write::{add, room_for_thread, to_store, vanished};
use crate::approval::{CommentDeed, NewComment};
use crate::body::{BodyRef, generation_column, seq_column};
use crate::cleanup::{BATCH, BATCHES, LIMIT};
use crate::tree::announce_changed;
use crate::write::retry;
use crate::{Committed, Db, DbError, Scope, WorkspaceSignal};

/// A thread about words of a page whose rows are written and whose words are not marked yet: it is not there.
///
/// Only [`Db::place_thread`] makes one. Whoever has it asks the page's room for the mark of [`Self::id`], and
/// then ends it in one of two ways: [`Db::tell_placed`] once the mark is stored, or [`Db::withdraw_thread`] if
/// it is certain that it never will be. One that is only dropped is cleaned up later.
#[derive(Debug)]
#[must_use = "a thread that is placed is to be marked, and then told or withdrawn"]
pub struct PlacedThread {
    workspace: WorkspaceId,
    /// As it is once it is there.
    made: Thread,
    /// What its rows are to be announced with.
    signals: Vec<WorkspaceSignal>,
}

/// What a thread that was deleted leaves in the text of its page. Its rows are gone, and a mark without them
/// is the mark of no thread, which nobody is shown anything for: it is taken off so that the words are as
/// they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftInText {
    /// It was about the page, or it is still there.
    Nothing,
    /// Its mark, unless its words are gone as well.
    Mark { body: BodyRef, thread: ThreadId },
}

impl PlacedThread {
    /// The thread whose mark is to be put on.
    #[must_use]
    pub fn id(&self) -> ThreadId {
        self.made.id
    }

    #[must_use]
    pub fn page(&self) -> PageId {
        self.made.page_id
    }
}

impl Db {
    /// Writes a thread about words of a page with its first comment, for whoever may comment there, as one
    /// that is not there yet: see the module. The change that the caller has named is the mark, so this stores
    /// no name, and whoever has to approve what a program does is asked here.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_thread`].
    pub async fn place_thread(
        &self,
        scope: &Scope,
        page: PageId,
        says: &CommentBody,
    ) -> Result<PlacedThread, DbError> {
        retry(|| self.place_thread_once(scope, page, says)).await
    }

    async fn place_thread_once(
        &self,
        scope: &Scope,
        page: PageId,
        says: &CommentBody,
    ) -> Result<PlacedThread, DbError> {
        let body = to_store(says)?;
        let mut tx = self.write_in(&scope.beforehand()).await?;
        // That it was done is written down with the mark.
        tx.only_asks();
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        room_for_thread(&mut tx, &live).await?;
        let thread = ThreadId::generate();
        // Not there: `not_there!`.
        sqlx::query(
            "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
             VALUES ($1, $2, $3, 'detached', $4)",
        )
        .bind(scope.workspace_id().0)
        .bind(thread.0)
        .bind(page.0)
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        let comment = add(&mut tx, &live, thread, &body, self.clock).await?;
        let wrote = Written::Said { says };
        let told = tell_people(&mut tx, &live, (thread, comment), wrote).await?;
        let new = NewComment::Thread;
        tx.tell_comments(&live, CommentDeed::Write { new, told })
            .await?;
        let reader = tx.scope().clone();
        let said = Said::BothEndsUnplaced;
        let found = thread_of(tx.conn(), &reader, (page, thread), said).await?;
        let found = found.ok_or_else(vanished)?;
        let names = people_of(tx.conn(), &reader, std::slice::from_ref(&found)).await?;
        let made = Thread {
            // What it is as soon as it is there, until the page is read with the mark.
            anchor: ThreadAnchor::Text { quote: None },
            ..found.thread(&names)?
        };
        live.belongs_to(&tx)?;
        announce_changed(&mut tx, [(page, live.list().effective())]);
        let signals = tx.commit_unannounced().await?;
        Ok(PlacedThread {
            workspace: scope.workspace_id(),
            made,
            signals,
        })
    }

    /// Announces a thread whose mark is stored, which is what made it be there, and gives it for the answer.
    /// `stored_at` is the version of the page that the room has stored the mark as: nobody has one who was not
    /// told by the room that it is stored.
    pub fn tell_placed(&self, placed: PlacedThread, stored_at: BodyPoint) -> (Thread, BodyPoint) {
        let PlacedThread {
            workspace,
            made,
            signals,
        } = placed;
        self.hub.announce(Committed::Workspace {
            id: workspace,
            signals,
        });
        (made, stored_at)
    }

    /// Takes a thread away that is not there and never will be, because the room has refused its mark. Twice,
    /// or for one that is there after all, it does nothing.
    ///
    /// # Errors
    ///
    /// Fails if the query fails. The thread then stays as it is, not there, until it is cleaned up.
    pub async fn withdraw_thread(&self, placed: PlacedThread) -> Result<(), DbError> {
        let gone = sqlx::query(concat!(
            "DELETE FROM comment_threads t WHERE ",
            unplaced_thread!("t", "$2", "$3"),
        ))
        .bind(placed.workspace.0)
        .bind(placed.made.page_id.0)
        .bind(placed.made.id.0)
        .execute(&self.pool);
        gone.await?;
        Ok(())
    }

    /// Deletes the threads that are not there and were written before this server, or a later one, became the
    /// one that writes: no room is left that could still store their marks, because whoever stores one has to
    /// be that server. Returns how many went. Their comments, and what was to be told of them, go with them.
    pub(crate) async fn drop_unplaced(&self) -> anyhow::Result<u64> {
        let mut deleted = 0;
        for _ in 0..BATCHES {
            let batch = sqlx::query(concat!(
                "DELETE FROM comment_threads t WHERE ",
                not_there!("t"),
                " AND (t.workspace_id, t.id) IN (
                   SELECT o.workspace_id, o.id FROM comment_threads o
                    WHERE ",
                not_there!("o"),
                " AND o.created_at < (SELECT started_at FROM server_writer)
                    LIMIT $1 FOR UPDATE SKIP LOCKED)",
            ))
            .bind(BATCH)
            .execute(&self.pool);
            let batch = tokio::time::timeout(LIMIT, batch).await??.rows_affected();
            deleted += batch;
            if batch < BATCH.unsigned_abs() {
                break;
            }
        }
        Ok(deleted)
    }
}

/// Makes the threads be there whose marks are stored by this transaction, each as the entry of its page that
/// is the mark. This is the one statement that makes a thread about words be there, and whoever calls it has
/// the [`ThreadMark`] of an edit that marks exactly that thread, with the rows of that edit.
///
/// A mark whose thread is not waiting for it changes nothing: there is text of other people in the same
/// transaction, so this is no reason to undo it. Such a mark is the mark of no thread.
pub(crate) async fn confirm_marks(
    conn: &mut PgConnection,
    marks: &[(BodyId, ThreadMark, LogSeq)],
) -> Result<(), DbError> {
    // Few edits are one.
    for (body, mark, seq) in marks {
        sqlx::query(concat!(
            "UPDATE comment_threads t SET anchor = 'text', marked_generation = $4, marked_seq = $5
              WHERE ",
            unplaced_thread!("t", "$2", "$3"),
        ))
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(mark.thread().0)
        .bind(generation_column(body.generation)?)
        .bind(seq_column(*seq))
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
