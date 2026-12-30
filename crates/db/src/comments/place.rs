//! Starting a thread about words of a page.
//!
//! Such a thread is in two places: its rows are here, written under the lock of the workspace, and the mark on
//! its words is in the text of the page, which the page's room makes and stores together with what people type.
//! No transaction holds both. So the thread is made in two steps that count as one change:
//!
//! 1. [`Db::place_thread`] writes the thread with its first comment, and whom to tell of it, as one that is
//!    **not there yet**: nobody reads it, answers in it or hears of it (`there!` in `read.rs`), nothing in
//!    anybody's inbox changes because of it, and what there is to announce is held back. This step has no name
//!    of its own.
//! 2. The room marks the words, and the transaction that stores the mark makes the thread be there
//!    ([`confirm_marks`]), with the one statement that can, and stores the name of the change with it. So
//!    **a thread about words is there exactly if its mark was stored**, whatever becomes of the server, of the
//!    database or of whoever asked in between. Whoever stored it announces it then ([`Db::tell_placed`]):
//!    nobody else can, and nobody has to wait for whoever asked.
//!
//! This server knows each thread that it is making (`under_way.rs`). A row that is not there and is not one of
//! those is nobody's: it takes no room on its page, and [`Db::tidy_placings`] takes it away, as soon as the
//! room has refused the mark ([`Db::withdraw_thread`]) and otherwise within the hour, also what a server
//! before this one left.

use std::collections::HashSet;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, CommentBody, PageId, Thread, ThreadId, WorkspaceId};
use zettel_collab::{BodyId, LogSeq, ThreadMark};

use super::read::{Said, not_there, people_of, there, this_thread, thread_of, unplaced_thread};
use super::told::{Written, tell_people};
use super::under_way::{Confirmed, UnderWay};
use super::write::{add, room_for_thread, to_store, vanished};
use crate::approval::{CommentDeed, Marked, NewComment};
use crate::body::{Writer, generation_column, seq_column};
use crate::cleanup::{BATCH, BATCHES, LIMIT};
use crate::inbox::tell_anew;
use crate::signal::AskedBy;
use crate::tree::announce_changed;
use crate::write::retry;
use crate::{Committed, Db, DbError, Scope};

/// A thread about words of a page whose rows are written and whose words are not marked yet: it is not there.
///
/// Only [`Db::place_thread`] makes one. Whoever has it asks the page's room for the mark of [`Self::id`], and
/// then ends it in one of two ways: [`Db::marked`] gives the thread once the mark is stored, and
/// [`Db::withdraw_thread`] takes it away if it is certain that it never will be. One that is only dropped
/// stays as it is: if its mark is stored after all it is there, and if not it goes with this server.
#[derive(Debug)]
#[must_use = "a thread that is placed is to be marked, and then given or withdrawn"]
pub struct PlacedThread {
    workspace: WorkspaceId,
    /// As it is once it is there.
    made: Box<Thread>,
    under: UnderWay,
}

impl PlacedThread {
    /// The thread whose mark is to be put on.
    #[must_use]
    pub const fn id(&self) -> ThreadId {
        self.under.thread()
    }

    #[must_use]
    pub const fn page(&self) -> PageId {
        self.under.page()
    }
}

impl Db {
    /// Writes a thread about words of a page with its first comment, for whoever may comment there, as one
    /// that is not there yet: see the module. The change that the caller has named is the mark, so this stores
    /// no name, and whoever has to approve what a program does is asked here, and told how much of the text
    /// is `marked`.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_thread`].
    pub async fn place_thread(
        &self,
        scope: &Scope,
        page: PageId,
        (says, marked): (&CommentBody, Marked),
    ) -> Result<PlacedThread, DbError> {
        retry(|| self.place_thread_once(scope, page, (says, marked))).await
    }

    async fn place_thread_once(
        &self,
        scope: &Scope,
        page: PageId,
        (says, marked): (&CommentBody, Marked),
    ) -> Result<PlacedThread, DbError> {
        let body = to_store(says)?;
        // Before anything of it is written, so that no row is ever nobody's while it is on its way.
        let under = self.placings.start(page);
        let thread = under.thread();
        let mut tx = self.write_in(&scope.beforehand()).await?;
        // That it was done is written down with the mark.
        tx.only_asks();
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let beside = self.placings.on_their_way(page, Some(thread));
        room_for_thread(&mut tx, &live, beside).await?;
        // The one statement that writes a thread which is not there.
        sqlx::query(
            "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
             VALUES ($1, $2, $3, 'placing', $4)",
        )
        .bind(scope.workspace_id().0)
        .bind(thread.0)
        .bind(page.0)
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        let comment = add(&mut tx, &live, thread, &body, self.clock).await?;
        let wrote = Written::SaidUnplaced { says };
        let told = tell_people(&mut tx, &live, (thread, comment), wrote).await?;
        let new = NewComment::ThreadOnWords(marked);
        tx.tell_comments(&live, CommentDeed::Write { new, told })
            .await?;
        let reader = tx.scope().clone();
        let said = Said::BothEndsUnplaced;
        let found = thread_of(tx.conn(), &reader, (page, thread), said).await?;
        let found = found.ok_or_else(vanished)?;
        let names = people_of(tx.conn(), &reader, std::slice::from_ref(&found)).await?;
        let made = found.thread(&names)?;
        live.belongs_to(&tx)?;
        announce_changed(&mut tx, [(page, live.list().effective())]);
        let signals = tx.commit_unannounced().await?;
        let workspace = scope.workspace_id();
        under.written(workspace, signals);
        Ok(PlacedThread {
            workspace,
            made: Box::new(made),
            under,
        })
    }

    /// The threads whose marks count as lying on words of this page when the mark of `placed` is put on: those
    /// that are there and about words, and those that this server is making. The answer is asked once the
    /// room comes to the mark, and has by then every thread that was made in between. The mark of any other
    /// thread is the mark of none, and takes no room.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn threads_beside(
        &self,
        placed: &PlacedThread,
    ) -> Result<impl FnOnce() -> Vec<ThreadId> + Send + 'static + use<>, DbError> {
        let page = placed.page();
        let there: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT t.id FROM comment_threads t
              WHERE t.workspace_id = $1 AND t.page_id = $2 AND t.marked_seq IS NOT NULL AND ",
            there!("t"),
        ))
        .bind(placed.workspace.0)
        .bind(page.0)
        .fetch_all(&self.pool)
        .await?;
        let placings = self.placings.clone();
        Ok(move || {
            let mut beside: Vec<ThreadId> = there.into_iter().map(ThreadId).collect();
            beside.extend(placings.live_on(page));
            beside
        })
    }

    /// The thread, if its mark is stored and it is there, as the transaction that stored the mark has said:
    /// nobody else can say so. Otherwise it comes back as it was.
    ///
    /// # Errors
    ///
    /// The same `placed`, whose mark is not known to be stored.
    pub fn marked(&self, placed: PlacedThread) -> Result<Thread, PlacedThread> {
        if placed.under.is_there() {
            Ok(*placed.made)
        } else {
            Err(placed)
        }
    }

    /// Takes a thread away that is not there and never will be, because the room has refused its mark. For
    /// one that is there after all, it does nothing.
    ///
    /// # Errors
    ///
    /// Fails if the query fails. The thread then stays as it is, not there and nobody's, until
    /// [`Db::tidy_placings`] takes it away.
    pub async fn withdraw_thread(&self, placed: PlacedThread) -> Result<(), DbError> {
        let gone = sqlx::query(concat!(
            "DELETE FROM comment_threads t WHERE ",
            unplaced_thread!("t", "$2", "$3"),
        ))
        .bind(placed.workspace.0)
        .bind(placed.page().0)
        .bind(placed.id().0)
        .execute(&self.pool);
        let gone = gone.await;
        placed.under.give_up();
        gone?;
        Ok(())
    }

    /// Announces the threads that are there now because their marks were stored, each once, and has the
    /// inboxes of those who are told of them thinned.
    pub(crate) fn tell_placed(&self, there: impl IntoIterator<Item = Confirmed>) {
        for confirmed in there {
            let db = self.clone();
            self.commits.spawn(async move {
                if let Err(error) = db.thin_told_of(confirmed.at()).await {
                    let error = anyhow::Error::from(error);
                    tracing::warn!(?error, "an inbox is thinned with the next comment");
                }
            });
            if let Some((id, signals)) = self.placings.stored(confirmed) {
                // Nobody searches for a comment.
                let committed = Committed::Workspace { id, signals };
                self.hub.announce(committed, AskedBy::Nobody);
            }
        }
    }

    /// Takes away the threads that are not there and are nobody's: this server is not making them, and no
    /// other server can store their marks, because whoever stores one has to be the server that writes, which
    /// `writer` is, or nothing goes. Returns how many went. Their comments, and what was to be told of them,
    /// go with them. A thread that this server has lost sight of, and that is there after all, is announced.
    ///
    /// # Errors
    ///
    /// Fails if a statement fails, or takes longer than a clean-up may.
    pub async fn tidy_placings(&self, writer: &Writer) -> anyhow::Result<u64> {
        self.tell_lost().await?;
        let mut deleted = 0;
        for _ in 0..BATCHES {
            let kept: Vec<Uuid> = self.placings.kept().iter().map(|it| it.0).collect();
            let found = sqlx::query_scalar(concat!(
                "SELECT t.id FROM comment_threads t WHERE ",
                not_there!("t"),
                " AND NOT (t.id = ANY($1)) LIMIT $2",
            ))
            .bind(kept)
            .bind(BATCH)
            .fetch_all(&self.pool);
            let found: Vec<Uuid> = tokio::time::timeout(LIMIT, found).await??;
            // Asked again, after the rows were read: one of this server that was written meanwhile had begun
            // before that, so it is among these or has ended.
            let kept: HashSet<ThreadId> = self.placings.kept().into_iter().collect();
            let nobodys = found.iter().filter(|id| !kept.contains(&ThreadId(**id)));
            let nobodys: Vec<Uuid> = nobodys.copied().collect();
            let gone = sqlx::query(concat!(
                "DELETE FROM comment_threads t WHERE t.id = ANY($1) AND ",
                not_there!("t"),
                " AND EXISTS (SELECT 1 FROM server_writer w WHERE w.epoch = $2)",
            ))
            .bind(nobodys)
            .bind(writer.epoch().0)
            .execute(&self.pool);
            deleted += tokio::time::timeout(LIMIT, gone).await??.rows_affected();
            if found.len() < usize::try_from(BATCH)? {
                break;
            }
        }
        Ok(deleted)
    }

    /// Announces the threads whose makers have stopped waiting and whose marks were stored all the same.
    async fn tell_lost(&self) -> anyhow::Result<()> {
        let lost: Vec<Uuid> = self.placings.lost().iter().map(|it| it.0).collect();
        if lost.is_empty() {
            return Ok(());
        }
        let found = sqlx::query_as(concat!(
            "SELECT t.workspace_id, t.id FROM comment_threads t WHERE t.id = ANY($1) AND ",
            there!("t"),
        ))
        .bind(lost)
        .fetch_all(&self.pool);
        let found: Vec<(Uuid, Uuid)> = tokio::time::timeout(LIMIT, found).await??;
        let there = found
            .into_iter()
            .map(|(workspace, thread)| Confirmed::read(WorkspaceId(workspace), ThreadId(thread)));
        self.tell_placed(there);
        Ok(())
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
        let thread = sqlx::query(concat!(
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
        if thread.rows_affected() > 0 {
            tell_anew(conn, (body.workspace, mark.thread())).await?;
        }
    }
    Ok(())
}

/// Which of the threads whose marks a save has stored, now or at a try whose answer was lost, are there with
/// them. Each is a [`Confirmed`] once the save is committed, and nothing else makes one.
pub(crate) async fn confirmed(
    conn: &mut PgConnection,
    marks: &[(BodyId, ThreadMark)],
) -> Result<Vec<Confirmed>, DbError> {
    let mut there = Vec::new();
    for (body, mark) in marks {
        let found: Option<Uuid> = sqlx::query_scalar(concat!(
            "SELECT t.id FROM comment_threads t WHERE t.marked_seq IS NOT NULL AND ",
            this_thread!("t", "$2", "$3"),
        ))
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(mark.thread().0)
        .fetch_optional(&mut *conn)
        .await?;
        there.extend(found.map(|thread| Confirmed::read(body.workspace, ThreadId(thread))));
    }
    Ok(there)
}
