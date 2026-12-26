//! From the numbers of `zettel-collab` to columns, and back.

use std::time::Duration;

use uuid::Uuid;
use zettel_api::{Block, BodyPoint};
use zettel_collab::{Generation, LogEntry, LogSeq, Position, WriterEpoch};

use crate::DbError;
use crate::codec::decode;

/// How long anything here may take, waiting included. A connection whose other end went silent never
/// answers, and there are few of them. Longer than Postgres lets one statement run.
const LIMIT: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 40 });

/// Gives up what takes too long, and undoes it. The pool then closes the connection if that is silent.
pub(super) async fn in_time<T>(
    work: impl Future<Output = Result<T, DbError>>,
) -> Result<T, DbError> {
    let done = tokio::time::timeout(LIMIT, work).await;
    done.unwrap_or_else(|late| Err(DbError::Unavailable(late.into())))
}

pub(super) fn generation_column(generation: Generation) -> Result<i32, DbError> {
    decode(generation.get())
}

pub(super) fn generation(column: i32) -> Result<Generation, DbError> {
    Ok(Generation::new(decode(column)?))
}

pub(super) fn seq_column(seq: LogSeq) -> i64 {
    i64::from(seq.get())
}

pub(super) fn seq(column: i64) -> Result<LogSeq, DbError> {
    Ok(LogSeq::new(decode(column)?))
}

pub(super) fn entry(seq_column: i64, writer: Uuid) -> Result<LogEntry, DbError> {
    Ok(LogEntry {
        seq: seq(seq_column)?,
        writer: WriterEpoch(writer),
    })
}

pub(super) fn point(generation_column: i32, seq: i64, writer: Uuid) -> Result<BodyPoint, DbError> {
    let generation = generation(generation_column)?;
    Ok(Position::new(generation, entry(seq, writer)?).into())
}

/// The driver is built without JSON, so blocks go as text: write `$1::jsonb` and read `blocks::text`.
pub(super) fn blocks_column(blocks: &[Block]) -> Result<String, DbError> {
    serde_json::to_string(blocks).map_err(|error| DbError::Internal(error.into()))
}

pub(super) fn blocks_from_column(json: &str) -> Result<Vec<Block>, DbError> {
    let blocks = serde_json::from_str(json);
    blocks.map_err(|error| DbError::Internal(error.into()))
}
