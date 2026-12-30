//! Bytes in `blob_chunks`. It keeps them as they are, not compressed, so Postgres cuts a part out of a chunk
//! without reading all of it.

use std::pin::pin;

use anyhow::anyhow;
use bytes::Bytes;
use futures_util::{Stream, StreamExt as _, stream};
use tokio::sync::SemaphorePermit;
use tokio::task::JoinSet;
use uuid::Uuid;
use zettel_api::WorkspaceId;

use super::store::{BlobRef, ByteRange, CHUNK_BYTES, Keys, PutError};
use crate::steps::statement;
use crate::write::{retry, waits_for_nothing};
use crate::{Db, DbError, Refusal};

const CHUNK: u64 = CHUNK_BYTES as u64;

/// How many chunks are written or read at the same time, for everybody together. Each needs a connection for a
/// moment, and there are 20 for all requests: whoever opens a page must not wait behind the files of others.
pub(crate) const CHUNKS_AT_ONCE: usize = 8;

/// How many chunks one statement deletes: 64 MiB, a fraction of a second.
const DELETED_AT_ONCE: i64 = 256;

pub(super) async fn put<E>(
    db: &Db,
    blob: &BlobRef,
    pieces: impl Stream<Item = Result<Bytes, E>>,
) -> Result<(), PutError<E>> {
    let mut pieces = pin!(pieces);
    let mut current = pieces.next().await.transpose().map_err(PutError::Source)?;
    for seq in 0.. {
        let Some(piece) = current else { break };
        let is_last = piece.len() != CHUNK_BYTES;
        let next = {
            let mut stored = pin!(insert(db, blob, seq, &piece));
            let mut next = pin!(pieces.next());
            tokio::select! {
                // Whoever sends the bytes may be slow, and has to hear of it.
                done = &mut stored => {
                    done.map_err(PutError::Store)?;
                    next.await
                }
                // Not given up in the middle, even if there is nothing more to store.
                next = &mut next => {
                    stored.await.map_err(PutError::Store)?;
                    next
                }
            }
        };
        current = next.transpose().map_err(PutError::Source)?;
        if is_last && current.is_some() {
            // Reading would look for the bytes in the wrong place.
            let error = anyhow!("a piece in the middle of a file has another size than the others");
            return Err(PutError::Store(DbError::Internal(error)));
        }
    }
    Ok(())
}

/// Waits until it is this one's turn, without a connection.
async fn turn(db: &Db) -> Result<SemaphorePermit<'_>, DbError> {
    let turn = db.chunk_turns.acquire().await;
    turn.map_err(|closed| DbError::Internal(closed.into()))
}

/// Stores one piece, without waiting until it is on the disk. That is safe: the commit that makes a file of
/// the pieces waits for all that was committed before it, and without that one they are of no use.
///
/// Holds on to the blob, which nothing else ties the pieces to: either it is there still, or whoever deletes it
/// waits, and sees them. For why the state is said like this see `give_up` in `incoming.rs`.
async fn insert(db: &Db, blob: &BlobRef, seq: i32, data: &[u8]) -> Result<(), DbError> {
    let _turn = turn(db).await?;
    let stored = sqlx::query(concat!(
        "WITH blob AS (SELECT 1 FROM blobs b WHERE b.workspace_id = $1 AND b.id = $2
                          AND b.state NOT IN ('ready', 'archive', 'picture')
                          AND EXISTS (SELECT 1 FROM workspaces w WHERE w.id = $1 AND w.deleted_at IS NULL)
                          FOR KEY SHARE OF b)
         INSERT INTO blob_chunks (workspace_id, blob_id, seq, data)
         SELECT $1, $2, $3, $4 FROM blob WHERE ",
        waits_for_nothing!(),
    ))
    .bind(blob.workspace.0)
    .bind(blob.id)
    .bind(seq)
    .bind(data);
    let stored = statement(stored.execute(&db.pool)).await?;
    if stored.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Refusal::UPLOAD_ENDED.into())
    }
}

/// A part of one chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slice {
    seq: u64,
    from: u64,
    length: u64,
}

/// The parts of chunks that `range` is made of.
fn slices(range: ByteRange) -> impl Iterator<Item = Slice> + Send {
    let ByteRange { start, end } = range;
    let chunks = if start < end {
        start / CHUNK..end.div_ceil(CHUNK)
    } else {
        0..0
    };
    chunks.map(move |seq| {
        let first = seq * CHUNK;
        let from = start.max(first) - first;
        Slice {
            seq,
            from,
            length: end.min(first + CHUNK) - first - from,
        }
    })
}

/// What is left to read.
struct Reader<I> {
    db: Db,
    workspace: WorkspaceId,
    id: Uuid,
    slices: I,
    /// The next chunk, on its way or here already. Never more than one.
    ahead: JoinSet<Result<Bytes, DbError>>,
}

impl<I: Iterator<Item = Slice>> Reader<I> {
    fn begin_next(&mut self) {
        if let Some(slice) = self.slices.next() {
            let (db, workspace, id) = (self.db.clone(), self.workspace, self.id);
            self.ahead
                .spawn(async move { fetch(&db, workspace, id, slice).await });
        }
    }
}

pub(super) fn read(
    db: &Db,
    blob: &BlobRef,
    range: ByteRange,
) -> impl Stream<Item = Result<Bytes, DbError>> + use<> {
    let reader = Reader {
        db: db.clone(),
        workspace: blob.workspace,
        id: blob.id,
        slices: slices(range),
        ahead: JoinSet::new(),
    };
    stream::try_unfold(reader, |mut reader| async move {
        if reader.ahead.is_empty() {
            reader.begin_next();
        }
        let Some(fetched) = reader.ahead.join_next().await else {
            return Ok(None);
        };
        let bytes = fetched.map_err(|error| DbError::Internal(error.into()))??;
        reader.begin_next();
        Ok(Some((bytes, reader)))
    })
}

async fn fetch(db: &Db, workspace: WorkspaceId, id: Uuid, slice: Slice) -> Result<Bytes, DbError> {
    let _turn = turn(db).await?;
    let int = |number: u64| i32::try_from(number).map_err(|error| DbError::Internal(error.into()));
    let found = sqlx::query_scalar(
        "SELECT substring(data FROM $4 FOR $5) FROM blob_chunks
          WHERE workspace_id = $1 AND blob_id = $2 AND seq = $3",
    )
    .bind(workspace.0)
    .bind(id)
    .bind(int(slice.seq)?)
    .bind(int(slice.from + 1)?)
    .bind(int(slice.length)?);
    let found: Option<Vec<u8>> = statement(found.fetch_optional(&db.pool)).await?;
    match found {
        Some(bytes) if bytes.len() as u64 == slice.length => Ok(bytes.into()),
        Some(_) | None => Err(DbError::Internal(anyhow!(
            "chunk {} of the blob {id} is not there or too short",
            slice.seq
        ))),
    }
}

/// Deletes a part of the chunks of these blobs, which are gone, and takes those blobs off the list of which no
/// chunk is left. Returns how many blobs that were. Nothing else deletes a chunk.
///
/// **A blob comes off the list by the statement that sees no chunk of it, and by nothing else.** This is the one
/// place that says so. How many rows the statement before it deleted says nothing about what is left: another
/// clean-up may delete the same rows beside this one, and so may the statement of one that was given up, which
/// Postgres goes on with. This one then waits for them, goes on behind them, and what it has not come to is still
/// there.
///
/// No chunk comes to a blob that is on the list: `insert` holds on to the blob, which is gone by then. So what
/// the second statement sees is so for good, however many of these run, are given up or end in the middle.
///
/// **Each statement takes its rows in the order of their keys, and all of them before it deletes one.** So two of
/// them never wait for each other: whichever comes second waits at the first row that both want, and has nothing
/// by then that the first comes to. Left to itself, a `DELETE` takes rows in the order of its plan, and Postgres
/// changes the plan of a statement that a connection has run five times.
///
/// Only beside something that takes these rows in another order can Postgres still end one of the two to let the
/// other go on: the statement of a server from before there was this order, which Postgres may still run when
/// the next server starts. The statement that is ended has done nothing then, and the part is done again.
pub(super) async fn delete_part(db: &Db, blobs: &Keys) -> Result<u64, DbError> {
    retry(|| async move {
        // From one blob to the next by the key, whatever Postgres believes about how many there are. The
        // `LIMIT` is what ends the taking, so no chunk is taken that this does not delete.
        sqlx::query(
            "WITH part AS MATERIALIZED (
               SELECT c.workspace_id, c.blob_id, c.seq
                 FROM (SELECT DISTINCT g.workspace_id, g.blob_id
                         FROM unnest($1::uuid[], $2::uuid[]) AS g (workspace_id, blob_id)
                        ORDER BY g.workspace_id, g.blob_id) gone
                CROSS JOIN LATERAL (
                  SELECT b.workspace_id, b.blob_id, b.seq FROM blob_chunks b
                   WHERE b.workspace_id = gone.workspace_id AND b.blob_id = gone.blob_id
                   ORDER BY b.seq LIMIT $3
                     FOR UPDATE) c
                LIMIT $3
             ) DELETE FROM blob_chunks WHERE (workspace_id, blob_id, seq) IN (SELECT * FROM part)",
        )
        .bind(&blobs.workspaces)
        .bind(&blobs.ids)
        .bind(DELETED_AT_ONCE)
        .execute(&db.pool)
        .await?;
        let emptied = sqlx::query(
            "WITH emptied AS MATERIALIZED (
               SELECT d.workspace_id, d.blob_id FROM dropped_blobs d
                WHERE (d.workspace_id, d.blob_id) IN (SELECT * FROM unnest($1::uuid[], $2::uuid[]))
                  AND NOT EXISTS (SELECT 1 FROM blob_chunks c
                                   WHERE c.workspace_id = d.workspace_id AND c.blob_id = d.blob_id)
                ORDER BY d.workspace_id, d.blob_id
                  FOR UPDATE OF d
             ) DELETE FROM dropped_blobs WHERE (workspace_id, blob_id) IN (SELECT * FROM emptied)",
        )
        .bind(&blobs.workspaces)
        .bind(&blobs.ids)
        .execute(&db.pool)
        .await?;
        Ok(emptied.rows_affected())
    })
    .await
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn cut(start: u64, end: u64) -> Vec<(u64, u64, u64)> {
        slices(ByteRange { start, end })
            .map(|slice| (slice.seq, slice.from, slice.length))
            .collect()
    }

    #[test]
    fn a_range_is_cut_where_the_chunks_are() {
        assert_eq!(cut(0, 0), []);
        assert_eq!(cut(7, 7), []);
        assert_eq!(cut(CHUNK, CHUNK), []);
        assert_eq!(cut(0, 1), [(0, 0, 1)]);
        assert_eq!(cut(0, CHUNK), [(0, 0, CHUNK)]);
        assert_eq!(cut(0, CHUNK + 1), [(0, 0, CHUNK), (1, 0, 1)]);
        assert_eq!(cut(CHUNK - 1, CHUNK), [(0, CHUNK - 1, 1)]);
        assert_eq!(cut(CHUNK - 1, CHUNK + 1), [(0, CHUNK - 1, 1), (1, 0, 1)]);
        assert_eq!(cut(CHUNK, CHUNK + 5), [(1, 0, 5)]);
        assert_eq!(
            cut(5, 3 * CHUNK - 5),
            [(0, 5, CHUNK - 5), (1, 0, CHUNK), (2, 0, CHUNK - 5)]
        );
    }

    proptest! {
        #[test]
        fn the_slices_are_the_range_without_holes(start in 0..5 * CHUNK, length in 0..5 * CHUNK) {
            let mut at = start;
            for slice in slices(ByteRange { start, end: start + length }) {
                prop_assert_eq!(slice.seq * CHUNK + slice.from, at);
                prop_assert!(slice.length > 0 && slice.from + slice.length <= CHUNK);
                at += slice.length;
            }
            prop_assert_eq!(at, start + length);
        }
    }
}
