//! The log, for a browser that comes back.

use bytes::Bytes;
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::BodyPoint;
use zettel_collab::{Generation, LogEntry, LogSeq, LogView, Position, StoredUpdate, WriterEpoch};

use super::BodyRef;
use super::column::{entry, generation, generation_column, seq, seq_column};
use crate::steps::statement;
use crate::{Db, DbError};

/// One part of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogPage {
    /// The next entries, without a gap, up to 1,000 or 1 MiB of them, and at least one.
    Entries {
        updates: Vec<StoredUpdate>,
        /// The last of them, for the point that the browser holds afterwards.
        last: LogEntry,
    },
    /// Nothing was stored after that entry.
    End,
    /// The entry after that one was cleaned away, or belongs to a document that the page no longer has:
    /// only the document helps.
    Hole,
}

#[derive(FromRow)]
struct ViewRow {
    generation: i32,
    snapshot_seq: i64,
    snapshot_writer: Uuid,
    last_row: Option<i64>,
    entry: Option<Uuid>,
    rows_after: i64,
}

/// A row for each entry, or one without an entry if there is none.
#[derive(FromRow)]
struct EntryRow {
    is_current: bool,
    snapshot_seq: i64,
    seq: Option<i64>,
    data: Option<Vec<u8>>,
    writer: Option<Uuid>,
}

impl Db {
    /// What the database has around the entry that `point` names, read in one statement.
    /// [`LogView::catch_up`] decides by it. `None` if the page was never opened, or is gone.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn log_view(
        &self,
        body: &BodyRef,
        point: &BodyPoint,
    ) -> Result<Option<LogView>, DbError> {
        let point = Position::from(*point);
        let row = sqlx::query_as(
            "SELECT d.generation, d.snapshot_seq, d.snapshot_writer,
                    (SELECT max(u.seq) FROM page_doc_update u
                      WHERE u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                        AND u.generation = d.generation) AS last_row,
                    (SELECT u.writer FROM page_doc_update u
                      WHERE u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                        AND u.generation = d.generation AND u.seq = $3) AS entry,
                    (SELECT count(*) FROM page_doc_update u
                      WHERE u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                        AND u.generation = d.generation AND u.seq > $3) AS rows_after
               FROM page_doc d WHERE d.workspace_id = $1 AND d.page_id = $2",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(seq_column(point.seq));
        let row: Option<ViewRow> = statement(row.fetch_optional(&self.pool)).await?;
        row.map(|row| row.view(point.seq)).transpose()
    }

    /// The entries after `after`, each as its author sent it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn log_after(
        &self,
        body: &BodyRef,
        generation: Generation,
        after: LogSeq,
    ) -> Result<LogPage, DbError> {
        // Adding up the lengths does not read the entries: those that are too much stay where they are.
        let rows = sqlx::query_as(
            "SELECT d.generation = $3 AS is_current, d.snapshot_seq, e.seq, e.data, e.writer
               FROM page_doc d
               LEFT JOIN LATERAL (
                    SELECT n.seq, n.data, n.writer FROM (
                           SELECT u.seq, u.data, u.writer,
                                  sum(octet_length(u.data)) OVER (ORDER BY u.seq) - octet_length(u.data)
                                  AS bytes_before
                             FROM (SELECT * FROM page_doc_update l
                                    WHERE l.workspace_id = d.workspace_id AND l.page_id = d.page_id
                                      AND l.generation = $3 AND l.seq > $4
                                    ORDER BY l.seq LIMIT 1000) u) n
                     WHERE n.bytes_before < 1048576) e ON d.generation = $3
              WHERE d.workspace_id = $1 AND d.page_id = $2
              ORDER BY e.seq",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(generation_column(generation)?)
        .bind(seq_column(after));
        let rows: Vec<EntryRow> = statement(rows.fetch_all(&self.pool)).await?;
        log_page(rows, seq_column(after))
    }
}

impl ViewRow {
    fn view(self, point: LogSeq) -> Result<LogView, DbError> {
        let last = self.last_row.unwrap_or(0).max(self.snapshot_seq);
        Ok(LogView {
            generation: generation(self.generation)?,
            last: seq(last)?,
            snapshot: entry(self.snapshot_seq, self.snapshot_writer)?,
            entry: self.entry.map(WriterEpoch),
            rest_is_there: self.rows_after == (last - seq_column(point)).max(0),
        })
    }
}

fn log_page(rows: Vec<EntryRow>, after: i64) -> Result<LogPage, DbError> {
    let mut last = (after, None);
    let mut updates = Vec::with_capacity(rows.len());
    for row in rows {
        let (Some(seq), Some(data), Some(writer)) = (row.seq, row.data, row.writer) else {
            let is_end = row.is_current && row.snapshot_seq <= after;
            return Ok(if is_end { LogPage::End } else { LogPage::Hole });
        };
        if seq != last.0 + 1 {
            return Ok(LogPage::Hole);
        }
        updates.push(StoredUpdate::from_log(Bytes::from(data)));
        last = (seq, Some(writer));
    }
    // No row at all: the page is gone.
    let Some(writer) = last.1 else {
        return Ok(LogPage::Hole);
    };
    Ok(LogPage::Entries {
        updates,
        last: entry(last.0, writer)?,
    })
}
