//! Storing what people type.
//!
//! Each page in a save is locked for as long as the transaction is open. Two saves of one page therefore
//! never run at the same time, however the first one was lost: while Postgres still has it, the page is
//! `Locked`, and afterwards it is certain which rows are there. The others in the save wait for neither.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_collab::{Batch, BatchOutcome, LogSeq, Row, SaveResult};
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation_column, seq_column};
use super::notes::NoteColumns;
use super::open::FIRST;
use super::rows::{ClientColumns, RowColumns};
use super::writer::Fenced;
use super::{Damage, Writer};
use crate::codec::decode;
use crate::comments::{Confirmed, confirm_marks, confirmed};
use crate::once::store_receipts;
use crate::write::{Lane, Ready};
use crate::{Db, DbError};

/// How long a save may take before its `COMMIT`, and how long that may take to answer. Together shorter
/// than a room waits before it gives a batch out again.
const LIMIT_BEFORE_COMMIT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 10 });
const COMMIT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// Why nothing is known to be stored of any page.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// Another server has started. This one has to stop.
    #[error("another server writes in this database now")]
    Fenced,
    /// The answer to `COMMIT` is missing. The same batches have to go again, each alone.
    #[error("nobody knows whether this was stored")]
    Unclear(#[source] DbError),
    /// Nothing was stored.
    #[error("nothing was stored")]
    Failed(#[source] DbError),
}

/// For everything before the `COMMIT`.
impl From<DbError> for SaveError {
    fn from(error: DbError) -> Self {
        if error.is_caused_by::<Fenced>() {
            Self::Fenced
        } else {
            Self::Failed(error)
        }
    }
}

/// A page of the save that is locked.
#[derive(FromRow)]
struct LockedRow {
    /// Which of the batches it belongs to, counted from 1.
    number: i64,
    generation: i32,
    damage: Option<String>,
    snapshot_seq: i64,
}

/// A row of the log with a number of the batch, or the one before that.
#[derive(FromRow)]
struct ThereRow {
    number: i64,
    seq: i64,
    writer: Uuid,
    /// Not for the entry before.
    data: Option<Vec<u8>>,
}

/// What the log has where a batch wants to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// It comes right after the last entry.
    Free,
    /// Its rows are there, from an attempt whose answer was lost.
    Repeated,
    /// Something else is there, or entries are missing before it.
    Taken,
}

/// Batches by their place in the call.
struct Save<'a> {
    batches: &'a [Arc<Batch>],
    results: Vec<SaveResult>,
}

impl Db {
    /// Stores the batches of several pages in one transaction, and says for each how it went, in their
    /// order.
    ///
    /// - A page that somebody else has locked is skipped and not waited for: `Locked`.
    /// - Rows, the owners of new client ids and the notes of unseen text of a page are stored together or
    ///   not at all.
    /// - Rows that are there already, byte for byte and by this server, are from an attempt whose answer was
    ///   lost: `Saved`. The notes then stay as they are, because they may have changed since. Other rows
    ///   under these numbers: `Conflict`, and none of the batch stays. The same if the entry before the
    ///   first is missing, because a hole would make the page unreadable.
    /// - A batch without rows only settles notes.
    /// - What a receipt says is stored with the new rows, or not at all.
    ///
    /// The outcomes that this gives are `Saved`, `Locked`, `Conflict`, `Gone`, `Replaced` and `Damaged`.
    /// `Failed` and `Unclear` are for the caller to say, from the error.
    ///
    /// It ends in time by itself. If the caller gives up earlier, that is as `Unclear`.
    ///
    /// # Errors
    ///
    /// See [`SaveError`].
    pub async fn save_bodies(
        &self,
        writer: &Writer,
        batches: &[Arc<Batch>],
    ) -> Result<Vec<BatchOutcome>, SaveError> {
        let writing = self.write_batches(writer, batches);
        let written = tokio::time::timeout(LIMIT_BEFORE_COMMIT, writing).await;
        let (ready, results, there) =
            written.map_err(|late| SaveError::Failed(DbError::Unavailable(late.into())))??;
        if results.contains(&SaveResult::Saved) {
            // Only its answer says that anything is stored.
            let committed = self.commit_body(ready, COMMIT_LIMIT).await;
            committed.map_err(|error| match error {
                DbError::OutcomeUnknown(_) => SaveError::Unclear(error),
                DbError::Unavailable(_)
                | DbError::Constraint { .. }
                | DbError::Refused(_)
                | DbError::RefusedNamed { .. }
                | DbError::Internal(_) => SaveError::Failed(error),
            })?;
            // Before the room hears of it, and with it whoever waits for their edit: they may search next.
            let saved = batches.iter().zip(&results);
            let saved = saved.filter(|(_, result)| **result == SaveResult::Saved);
            self.hub.moves.note_text(saved.map(|(batch, _)| &**batch));
            // Whoever asked for a comment about words may be gone: the save says that it is there.
            self.tell_placed(there);
        } else {
            // What the outcomes say of a page is what the next save of it will find.
            ready.undo().await;
        }
        let outcomes = batches.iter().zip(results);
        Ok(outcomes
            .map(|(batch, result)| batch.ended(result))
            .collect())
    }

    async fn write_batches(
        &self,
        writer: &Writer,
        batches: &[Arc<Batch>],
    ) -> Result<(Ready, Vec<SaveResult>, Vec<Confirmed>), DbError> {
        // Before a connection: while nobody knows what became of too many saves, this one is held back.
        let patience = self.body_pool.options().get_acquire_timeout();
        let place = self
            .places
            .enter(Lane::Bodies, None)?
            .place(patience)
            .await?;
        let mut tx = self.body_pool.begin().await?;
        writer.hold(&mut tx).await?;
        let mut save = Save {
            batches,
            results: vec![SaveResult::Locked; batches.len()],
        };
        save.write(&mut tx, writer).await?;
        let there = save.marked(&mut tx).await?;
        Ok((Ready::make(tx, place).await?, save.results, there))
    }
}

impl<'a> Save<'a> {
    async fn write(&mut self, conn: &mut PgConnection, writer: &Writer) -> Result<(), DbError> {
        let locked = self.lock(conn).await?;
        self.look_for_gone(conn, &locked).await?;
        let writable = self.writable(locked)?;
        let there = self.look(conn, &writable).await?;
        let mut free = Vec::new();
        for (at, snapshot_seq) in writable {
            let batch: &Batch = &self.batches[at];
            let there = there.get(&at).map_or(&[][..], Vec::as_slice);
            self.results[at] = match place(batch, snapshot_seq, there, writer) {
                Place::Free => {
                    free.push(batch);
                    SaveResult::Saved
                }
                Place::Repeated => SaveResult::Saved,
                Place::Taken => SaveResult::Conflict,
            };
        }
        store(conn, writer, &free).await
    }

    /// The comment threads that are there with the marks of what is stored, by this transaction or by one
    /// before it whose answer was lost.
    async fn marked(&self, conn: &mut PgConnection) -> Result<Vec<Confirmed>, DbError> {
        let saved = self.batches.iter().zip(&self.results);
        let saved = saved.filter(|(_, result)| **result == SaveResult::Saved);
        let marks = saved.flat_map(|(batch, _)| {
            let body = batch.body();
            batch.marks().map(move |(mark, _)| (body, mark))
        });
        let marks: Vec<_> = marks.collect();
        confirmed(conn, &marks).await
    }

    /// Locks those pages that nobody else has locked.
    async fn lock(&self, conn: &mut PgConnection) -> Result<Vec<LockedRow>, DbError> {
        let locked = self.lock_rows(conn).await?;
        if locked.len() < self.batches.len() && self.make_lost_rows(conn).await? {
            return self.lock_rows(conn).await;
        }
        Ok(locked)
    }

    /// Makes the first documents that are missing of pages which are there. Whoever opened such a page did not wait until
    /// the copies of the database had its empty document, and one of them has taken over without it (`looking.rs`). What
    /// was typed in it since must not be lost with it. A page that somebody is deleting is not waited for.
    async fn make_lost_rows(&self, conn: &mut PgConnection) -> Result<bool, DbError> {
        let (workspaces, pages) = self.pages();
        let made = sqlx::query(
            "INSERT INTO page_doc (workspace_id, page_id, snapshot_writer, schema_version)
             SELECT p.workspace_id, p.id, p.id, $4
               FROM pages p JOIN unnest($1::uuid[], $2::uuid[], $3::bool[]) AS b (workspace_id, page_id, is_first)
                 ON p.workspace_id = b.workspace_id AND p.id = b.page_id
              WHERE b.is_first
                AND NOT EXISTS (SELECT 1 FROM page_doc d
                                 WHERE d.workspace_id = p.workspace_id AND d.page_id = p.id)
                FOR KEY SHARE OF p SKIP LOCKED
             ON CONFLICT (workspace_id, page_id) DO NOTHING",
        )
        .bind(workspaces)
        .bind(pages)
        .bind(self.are_first())
        .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
        .execute(conn)
        .await?;
        Ok(made.rows_affected() > 0)
    }

    async fn lock_rows(&self, conn: &mut PgConnection) -> Result<Vec<LockedRow>, DbError> {
        let (workspaces, pages) = self.pages();
        let locked = sqlx::query_as(
            "SELECT b.number, d.generation, d.damage, d.snapshot_seq
               FROM unnest($1::uuid[], $2::uuid[]) WITH ORDINALITY AS b (workspace_id, page_id, number)
               JOIN page_doc d ON d.workspace_id = b.workspace_id AND d.page_id = b.page_id
              ORDER BY d.page_id, b.number
                FOR NO KEY UPDATE OF d SKIP LOCKED",
        )
        .bind(workspaces)
        .bind(pages)
        .fetch_all(conn)
        .await?;
        Ok(locked)
    }

    fn pages(&self) -> (Vec<Uuid>, Vec<Uuid>) {
        let bodies = self.batches.iter().map(|batch| batch.body());
        bodies.map(|body| (body.workspace.0, body.page.0)).unzip()
    }

    /// Which of the batches begin the first document of their page. Before one of those nothing was saved there.
    fn are_first(&self) -> Vec<bool> {
        let first = LogSeq::new(1);
        let batches = self.batches.iter();
        batches
            .map(|batch| batch.body().generation == FIRST && batch.first() == first)
            .collect()
    }

    /// Tells pages that are gone from those that somebody else has locked. One whose first document could not be made
    /// again now, because somebody has the page itself, is not gone before that one says so.
    async fn look_for_gone(
        &mut self,
        conn: &mut PgConnection,
        locked: &[LockedRow],
    ) -> Result<(), DbError> {
        if locked.len() == self.batches.len() {
            return Ok(());
        }
        let (workspaces, pages) = self.pages();
        let gone: Vec<i64> = sqlx::query_scalar(
            "SELECT b.number
               FROM unnest($1::uuid[], $2::uuid[], $3::bool[])
                    WITH ORDINALITY AS b (workspace_id, page_id, is_first, number)
              WHERE NOT EXISTS (SELECT 1 FROM page_doc d
                                 WHERE d.workspace_id = b.workspace_id AND d.page_id = b.page_id)
                AND NOT (b.is_first AND EXISTS (
                         SELECT 1 FROM pages p WHERE p.workspace_id = b.workspace_id AND p.id = b.page_id))",
        )
        .bind(workspaces)
        .bind(pages)
        .bind(self.are_first())
        .fetch_all(conn)
        .await?;
        for number in gone {
            self.results[index(number)?] = SaveResult::Gone;
        }
        Ok(())
    }

    /// Those of the locked pages that still have the document which the batch is for, each with the end of
    /// its snapshot. A page that is in the call twice is written once, and the other time stays `Locked`.
    fn writable(&mut self, locked: Vec<LockedRow>) -> Result<Vec<(usize, i64)>, DbError> {
        let mut writable = Vec::with_capacity(locked.len());
        let mut pages = HashSet::new();
        for row in locked {
            let at = index(row.number)?;
            let body = self.batches[at].body();
            if row.generation != generation_column(body.generation)? {
                self.results[at] = SaveResult::Replaced;
            } else if let Some(damage) = &row.damage {
                Damage::from_column(damage)?;
                self.results[at] = SaveResult::Damaged;
            } else if pages.insert(body) {
                writable.push((at, row.snapshot_seq));
            }
        }
        Ok(writable)
    }

    /// The rows with the numbers of each batch, and the one before. A statement of its own: it sees what was
    /// stored before the pages were locked, and nobody stores anything there now.
    async fn look(
        &self,
        conn: &mut PgConnection,
        writable: &[(usize, i64)],
    ) -> Result<HashMap<usize, Vec<ThereRow>>, DbError> {
        let mut columns = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (workspaces, pages, generations, first, past) = &mut columns;
        for (at, _) in writable {
            let batch = &self.batches[*at];
            let body = batch.body();
            workspaces.push(body.workspace.0);
            pages.push(body.page.0);
            generations.push(generation_column(body.generation)?);
            first.push(seq_column(batch.first()));
            past.push(seq_column(batch.first()) + decode::<_, i64>(batch.rows().count())?);
        }
        let found: Vec<ThereRow> = sqlx::query_as(
            "SELECT b.number, u.seq, u.writer, CASE WHEN u.seq >= b.first THEN u.data END AS data
               FROM unnest($1::uuid[], $2::uuid[], $3::int[], $4::bigint[], $5::bigint[])
                    WITH ORDINALITY AS b (workspace_id, page_id, generation, first, past, number)
               JOIN page_doc_update u ON u.workspace_id = b.workspace_id AND u.page_id = b.page_id
                AND u.generation = b.generation AND u.seq >= b.first - 1 AND u.seq < b.past
              ORDER BY b.number, u.seq",
        )
        .bind(columns.0)
        .bind(columns.1)
        .bind(columns.2)
        .bind(columns.3)
        .bind(columns.4)
        .fetch_all(conn)
        .await?;
        let mut there: HashMap<usize, Vec<ThereRow>> = HashMap::new();
        for row in found {
            let (at, _) = writable[index(row.number)?];
            there.entry(at).or_default().push(row);
        }
        Ok(there)
    }
}

/// From a number that Postgres counted from 1.
fn index(number: i64) -> Result<usize, DbError> {
    decode(number - 1)
}

/// `there` is in the order of its numbers.
fn place(batch: &Batch, snapshot_seq: i64, there: &[ThereRow], writer: &Writer) -> Place {
    if batch.rows().next().is_none() {
        // Notes have no place in the log.
        return Place::Free;
    }
    let first = seq_column(batch.first());
    let (before, there) = there.split_at(there.partition_point(|row| row.seq < first));
    if there.is_empty() && snapshot_seq < first {
        let follows = snapshot_seq == first - 1 || !before.is_empty();
        return if follows { Place::Free } else { Place::Taken };
    }
    // Even if a snapshot has them by now, the rows stay for days.
    let is_same = |(new, old): (&Row, &ThereRow)| {
        seq_column(new.seq) == old.seq
            && old.writer == writer.epoch().0
            && old.data.as_deref() == Some(new.update.as_bytes())
    };
    if there.len() == batch.rows().count() && batch.rows().zip(there).all(is_same) {
        Place::Repeated
    } else {
        Place::Taken
    }
}

/// Stores batches that come right after the last entry of their page.
async fn store(conn: &mut PgConnection, writer: &Writer, free: &[&Batch]) -> Result<(), DbError> {
    let mut rows = RowColumns::default();
    let mut clients = ClientColumns::default();
    let mut notes = NoteColumns::default();
    let receipts = free.iter().flat_map(|batch| {
        let body = batch.body();
        batch.receipts().map(move |receipt| (body, receipt))
    });
    let receipts: Vec<_> = receipts.collect();
    let changes: Vec<_> = free
        .iter()
        .flat_map(|batch| batch.notes().map(|change| (batch.body(), change)))
        .collect();
    for (body, change) in &changes {
        notes.add(body, change)?;
    }
    for batch in free {
        let body = batch.body();
        batch.rows().try_for_each(|row| rows.add(&body, row))?;
        batch
            .clients()
            .try_for_each(|client| clients.add(&body, client))?;
    }
    let marks = free.iter().flat_map(|batch| {
        let body = batch.body();
        batch.marks().map(move |(mark, seq)| (body, mark, seq))
    });
    let marks: Vec<_> = marks.collect();
    clients.store(conn).await?;
    rows.store(conn, writer).await?;
    notes.store(conn).await?;
    // With the rows that are the marks, or not at all: a thread about words is there exactly if they are.
    confirm_marks(conn, &marks).await?;
    store_receipts(conn, &receipts).await
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
