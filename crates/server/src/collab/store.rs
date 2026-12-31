//! What rooms, the saver and the background work ask of the database.
//!
//! It is a trait so that tests can put something in its place that fails, hangs, or loses an answer. There
//! is one server that may write bodies, so an implementation has the right to and nobody else passes it on.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use zettel_api::{BodyPoint, PageId, UserId};
use zettel_collab::{
    Batch, BatchOutcome, Generation, LogSeq, LogView, OpenBody, Position, WriterEpoch,
};
use zettel_db::body::{
    Behind, BodyRef, DamagedBody, Kept, LogPage, NewBody, NewRevision, NewSnapshot, Opened,
    Projection, ReadBody, Recovery, Restart, SaveError, Writer,
};
use zettel_db::comments::MarkLeft;
use zettel_db::{Db, DbError, Scope};
use zettel_doc::engine::ClientId;

use super::VersionTurn;

/// The answer of a store.
pub type Stored<'a, T, E = DbError> = BoxFuture<'a, Result<T, E>>;

/// Where bodies are stored. Every function is described at the one of the same name in [`Db`].
pub trait BodyStore: std::fmt::Debug + Send + Sync + 'static {
    /// This start of the server, which stands beside everything that is written.
    fn epoch(&self) -> WriterEpoch;

    fn body_bytes(&self, body: BodyRef) -> Stored<'_, usize>;

    /// The right to write bodies itself, for a transaction that makes pages together with what is on them.
    /// `None` for a store that is no database.
    fn writer(&self) -> Option<&Writer> {
        None
    }

    fn open_body(&self, body: BodyRef) -> Stored<'_, Opened<OpenBody>>;
    fn read_body(&self, body: BodyRef) -> Stored<'_, Opened<ReadBody>>;
    fn client_owner(
        &self,
        body: BodyRef,
        generation: Generation,
        client: ClientId,
    ) -> Stored<'_, Option<UserId>>;

    fn log_view(&self, body: BodyRef, point: BodyPoint) -> Stored<'_, Option<LogView>>;
    fn log_after(
        &self,
        body: BodyRef,
        generation: Generation,
        after: LogSeq,
    ) -> Stored<'_, LogPage>;

    fn save_bodies(&self, batches: Vec<Arc<Batch>>) -> Stored<'_, Vec<BatchOutcome>, SaveError>;

    fn store_projection(&self, body: BodyRef, projection: Projection) -> Stored<'_, bool>;
    fn store_snapshot(&self, body: BodyRef, new: NewSnapshot) -> Stored<'_, bool>;
    fn capture_revision<'a>(
        &'a self,
        turn: &'a VersionTurn,
        revision: NewRevision,
    ) -> Stored<'a, Option<Kept>>;
    fn forget_revision<'a>(&'a self, turn: &'a VersionTurn, kept: Kept) -> Stored<'a, ()>;
    fn mark_damaged(&self, body: BodyRef, damaged: DamagedBody) -> Stored<'_, bool>;
    fn start_over(
        &self,
        body: BodyRef,
        restart: Restart,
        new: NewBody,
    ) -> Stored<'_, Option<Position>>;
    fn recover_body<'a>(
        &'a self,
        scope: &'a Scope,
        turn: &'a VersionTurn,
        recovery: Recovery,
        new: NewBody,
    ) -> Stored<'a, Option<Position>>;

    fn bodies_behind(&self, after: Option<PageId>, limit: u32) -> Stored<'_, Vec<Behind>>;
    fn clean_log(&self) -> Stored<'_, u64>;
    fn thin_versions(&self) -> Stored<'_, usize>;

    /// The marks of deleted comment threads that are still on the words of their pages. A store that is no
    /// database has none.
    fn marks_left(&self, _after: Option<MarkLeft>, _limit: u32) -> Stored<'_, Vec<MarkLeft>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn mark_taken_off(&self, _left: MarkLeft) -> Stored<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    /// Takes away the comment threads that are not there and that nobody is making, and says how many.
    fn tidy_placings(&self) -> Stored<'_, u64, anyhow::Error> {
        Box::pin(async { Ok(0) })
    }
}

/// The database, with the right to write bodies in it. Rooms and the work in the background wait for its answers, and
/// each of these functions of [`Db`] ends in time by itself.
#[derive(Debug, Clone)]
pub struct WriterDb {
    db: Db,
    writer: Writer,
}

impl WriterDb {
    #[must_use]
    pub fn new(db: Db, writer: Writer) -> Self {
        Self { db, writer }
    }
}

impl BodyStore for WriterDb {
    fn epoch(&self) -> WriterEpoch {
        self.writer.epoch()
    }

    fn body_bytes(&self, body: BodyRef) -> Stored<'_, usize> {
        Box::pin(async move { self.db.body_bytes(&body).await })
    }

    fn writer(&self) -> Option<&Writer> {
        Some(&self.writer)
    }

    fn open_body(&self, body: BodyRef) -> Stored<'_, Opened<OpenBody>> {
        Box::pin(async move { self.db.open_body(&self.writer, &body).await })
    }

    fn read_body(&self, body: BodyRef) -> Stored<'_, Opened<ReadBody>> {
        Box::pin(async move { self.db.read_body(&body).await })
    }

    fn client_owner(
        &self,
        body: BodyRef,
        generation: Generation,
        client: ClientId,
    ) -> Stored<'_, Option<UserId>> {
        Box::pin(async move { self.db.client_owner(&body, generation, client).await })
    }

    fn log_view(&self, body: BodyRef, point: BodyPoint) -> Stored<'_, Option<LogView>> {
        Box::pin(async move { self.db.log_view(&body, &point).await })
    }

    fn log_after(
        &self,
        body: BodyRef,
        generation: Generation,
        after: LogSeq,
    ) -> Stored<'_, LogPage> {
        Box::pin(async move { self.db.log_after(&body, generation, after).await })
    }

    fn save_bodies(&self, batches: Vec<Arc<Batch>>) -> Stored<'_, Vec<BatchOutcome>, SaveError> {
        Box::pin(async move { self.db.save_bodies(&self.writer, &batches).await })
    }

    fn store_projection(&self, body: BodyRef, projection: Projection) -> Stored<'_, bool> {
        Box::pin(async move {
            let stored = self.db.store_projection(&self.writer, &body, &projection);
            stored.await
        })
    }

    fn store_snapshot(&self, body: BodyRef, new: NewSnapshot) -> Stored<'_, bool> {
        Box::pin(async move { self.db.store_snapshot(&self.writer, &body, &new).await })
    }

    fn capture_revision<'a>(
        &'a self,
        turn: &'a VersionTurn,
        revision: NewRevision,
    ) -> Stored<'a, Option<Kept>> {
        Box::pin(async move {
            let body = turn.body();
            let captured = self.db.capture_revision(&self.writer, &body, &revision);
            captured.await
        })
    }

    fn forget_revision<'a>(&'a self, turn: &'a VersionTurn, kept: Kept) -> Stored<'a, ()> {
        Box::pin(async move {
            let body = turn.body();
            self.db.forget_revision(&self.writer, &body, kept).await
        })
    }

    fn mark_damaged(&self, body: BodyRef, damaged: DamagedBody) -> Stored<'_, bool> {
        Box::pin(async move { self.db.mark_damaged(&self.writer, &body, damaged).await })
    }

    fn start_over(
        &self,
        body: BodyRef,
        restart: Restart,
        new: NewBody,
    ) -> Stored<'_, Option<Position>> {
        Box::pin(async move { self.db.start_over(&self.writer, &body, restart, &new).await })
    }

    fn recover_body<'a>(
        &'a self,
        scope: &'a Scope,
        turn: &'a VersionTurn,
        recovery: Recovery,
        new: NewBody,
    ) -> Stored<'a, Option<Position>> {
        Box::pin(async move {
            let page = turn.body().page_id();
            let recovered = self
                .db
                .recover_body(&self.writer, scope, page, &recovery, &new);
            recovered.await
        })
    }

    fn bodies_behind(&self, after: Option<PageId>, limit: u32) -> Stored<'_, Vec<Behind>> {
        Box::pin(self.db.bodies_behind(after, limit))
    }

    fn clean_log(&self) -> Stored<'_, u64> {
        Box::pin(self.db.clean_log(&self.writer))
    }

    fn thin_versions(&self) -> Stored<'_, usize> {
        Box::pin(self.db.thin_versions(&self.writer))
    }

    fn marks_left(&self, after: Option<MarkLeft>, limit: u32) -> Stored<'_, Vec<MarkLeft>> {
        Box::pin(async move { self.db.marks_left(after.as_ref(), limit).await })
    }

    fn mark_taken_off(&self, left: MarkLeft) -> Stored<'_, ()> {
        Box::pin(async move { self.db.mark_taken_off(&left).await })
    }

    fn tidy_placings(&self) -> Stored<'_, u64, anyhow::Error> {
        Box::pin(self.db.tidy_placings(&self.writer))
    }
}
