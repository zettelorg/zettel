//! From the numbers of `zettel-collab` to columns, and back.

use uuid::Uuid;
use zettel_api::BodyPoint;
use zettel_collab::{Generation, LogEntry, LogSeq, Position, WriterEpoch};

use crate::DbError;
use crate::codec::decode;

pub(crate) fn generation_column(generation: Generation) -> Result<i32, DbError> {
    decode(generation.get())
}

pub(super) fn generation(column: i32) -> Result<Generation, DbError> {
    Ok(Generation::new(decode(column)?))
}

pub(crate) fn seq_column(seq: LogSeq) -> i64 {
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
