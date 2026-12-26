//! Somebody on their way to a page, and after that: whether they still may be there.
//!
//! The order matters. First a place in the room, which keeps it open. Then what the person may do, looked up
//! again although it was before the upgrade. Only then the first letter of the page. A change of access that
//! comes at any moment is announced to the socket, which has been listening since before the first look.

use std::convert::Infallible;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::body::Bytes;
use tokio::sync::mpsc;
use zettel_api::{AccessLevel, BodyPoint};
use zettel_collab::frames::{Join, LogFrame, ServerFrame};
use zettel_collab::{
    CatchUp, CloseReason, Entering, Generation, Have, History, LogSeq, Position, Reserve,
    StoredUpdate,
};
use zettel_db::DbError;
use zettel_db::body::LogPage;

use super::{End, Table};
use crate::collab::access::{NoLevel, look, turned_away};
use crate::collab::budgets::LARGE_DOCUMENT;
use crate::collab::outbox::{Outbox, Signs};
use crate::collab::room::ToRoom;
use crate::collab::{now, sleep_until};
use crate::http::lines::Turn;

/// Between two looks although nothing was announced: a session or token expires in silence.
const LOOK_AGAIN: Duration = Duration::from_mins(5);
/// The same after the database did not answer.
const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(5);

/// A part of the log that is smaller than this in both ways was the last one. The room has what came since.
const FULL_ROWS: usize = 500;
const FULL_BYTES: usize = 512 << 10;

pub(super) struct Guest<'a> {
    table: &'a Table<'a>,
    join: Join,
    /// To the client, before the room says anything.
    pages: mpsc::Sender<Bytes>,
    signs: Signs,
    /// Everything up to here is with the client, or on its way.
    point: Option<BodyPoint>,
    /// What the room knows, or will know next.
    level: AccessLevel,
    /// While a large document is made, others who want one of this page wait.
    making: Option<Turn>,
    /// And until the last part of the log or the document has gone out, not too many others have one in
    /// memory.
    sending: Option<Turn>,
}

impl<'a> Guest<'a> {
    pub(super) fn new(
        table: &'a Table<'a>,
        join: Join,
        pages: mpsc::Sender<Bytes>,
        signs: Signs,
    ) -> Self {
        Self {
            table,
            point: join.point,
            join,
            pages,
            signs,
            level: AccessLevel::View,
            making: None,
            sending: None,
        }
    }

    pub(super) async fn run(mut self, outbox: Outbox) -> End {
        match self.visit(outbox).await {
            Err(end) => end,
        }
    }

    async fn visit(&mut self, outbox: Outbox) -> Result<Infallible, End> {
        let generation = self.table.seat.opened().await?;
        self.reserve(generation, outbox).await?;
        self.look().await?.map_err(turned_away)?;
        loop {
            let have = self.catch_up(generation).await?;
            // It may have changed while the log was read.
            self.be_certain().await?;
            let entering = Entering {
                peer: self.table.visit.peer,
                level: self.level,
                have,
            };
            self.table.seat.send(ToRoom::Enter(entering)).await?;
            self.stay().await?;
        }
    }

    async fn reserve(&self, generation: Generation, outbox: Outbox) -> Result<(), End> {
        let is_other = |point: BodyPoint| Position::from(point).generation != generation;
        if self.point.is_some_and(is_other) {
            return Err(End::Closed(CloseReason::StartedOver));
        }
        let (visit, client) = (self.table.visit, self.join.client);
        let store = &visit.rooms.store;
        let owner = store.client_owner(visit.body, generation, client).await;
        let reserve = Reserve {
            peer: visit.peer,
            client,
            person: visit.person.clone(),
            stored_owner: owner.map_err(turned_away)?,
        };
        let letter = ToRoom::Reserve { reserve, outbox };
        self.table.seat.send(letter).await?;
        self.table.has_reserved.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Looks up what the person may do now. An error inside says that nobody knows.
    async fn look(&mut self) -> Result<Result<(), DbError>, End> {
        let visit = self.table.visit;
        let (watch, visitor) = (&visit.watch, visit.watch.visitor());
        // An error would only mean that there is no limit.
        let _turn = visit
            .rooms
            .budgets
            .looks
            .line(visitor.workspace)
            .turn()
            .await;
        let changes = watch.changes();
        match look(&visit.db, visitor).await {
            Ok(level) => {
                self.level = level;
                watch.looked(changes);
                Ok(Ok(()))
            }
            Err(NoLevel::SignedOut) => Err(End::Closed(watch.why_signed_out().await)),
            Err(NoLevel::Forbidden) => Err(End::Closed(CloseReason::Forbidden)),
            Err(NoLevel::Unknown(error)) => Ok(Err(error)),
        }
    }

    async fn be_certain(&mut self) -> Result<(), End> {
        while !self.table.visit.watch.is_certain() {
            self.look().await?.map_err(turned_away)?;
        }
        Ok(())
    }

    /// Brings the client up to where the room can go on, straight from the log.
    async fn catch_up(&mut self, generation: Generation) -> Result<Have, End> {
        let visit = self.table.visit;
        // Whoever comes back with a window full of tabs has to wait a moment. An error would only mean that
        // there is no limit.
        let line = visit.rooms.budgets.catch_ups.line(visit.person.user_id);
        // Nobody waits for a place while they have one, or eight tabs could wait for each other for ever.
        (self.making, self.sending) = (None, None);
        self.sending = line.turn().await.ok();
        let Some(point) = self.point else {
            return self.document(History::NothingToSay).await;
        };
        let view = visit.rooms.store.log_view(visit.body, point).await;
        let view = view.map_err(turned_away)?.ok_or(CloseReason::Gone)?;
        match view.catch_up(Some(point)) {
            CatchUp::After(after) => self.read_log(generation, point, after).await,
            CatchUp::Document(history) => self.document(history).await,
            CatchUp::OtherGeneration => Err(End::Closed(CloseReason::StartedOver)),
        }
    }

    async fn read_log(
        &mut self,
        generation: Generation,
        mut point: BodyPoint,
        mut after: LogSeq,
    ) -> Result<Have, End> {
        let visit = self.table.visit;
        loop {
            let page = visit.rooms.store.log_after(visit.body, generation, after);
            match page.await.map_err(turned_away)? {
                LogPage::Entries { updates, last } => {
                    after = last.seq;
                    point = Position::new(generation, last).into();
                    let is_last = !is_full(&updates);
                    self.be_certain().await?;
                    self.send_log(point, updates).await?;
                    self.point = Some(point);
                    if is_last {
                        return Ok(Have::Through(point));
                    }
                }
                LogPage::End => return Ok(Have::Through(point)),
                // It was cleaned away meanwhile.
                LogPage::Hole => return self.document(History::NotKnown).await,
            }
        }
    }

    /// Waits until the part before has gone out.
    async fn send_log(&self, through: BodyPoint, entries: Vec<StoredUpdate>) -> Result<(), End> {
        let frame = ServerFrame::Log(LogFrame {
            through,
            received: 0,
            entries,
        });
        let sent = self.pages.send(frame.encode()).await;
        // The writer has the other end for as long as this runs.
        sent.map_err(|_gone| End::Left)
    }

    /// The room makes it when the client enters. Of a large one there are not many at a time.
    async fn document(&mut self, history: History) -> Result<Have, End> {
        let visit = self.table.visit;
        if self.table.seat.bytes() >= LARGE_DOCUMENT {
            let budgets = &visit.rooms.budgets;
            let of_page = budgets.documents_of_page.line(visit.body.page_id());
            let in_memory = budgets.large_documents.line(visit.person.user_id);
            self.sending = None;
            // In this order: whoever waits for this page keeps nobody from another. An error would only
            // mean that there is no limit.
            self.making = of_page.turn().await.ok();
            self.sending = in_memory.turn().await.ok();
        }
        Ok(Have::Document {
            state_vector: self.join.state_vector.clone(),
            history,
        })
    }

    /// Looks after the access of somebody on the page. Returns when they have to catch up again.
    async fn stay(&mut self) -> Result<(), End> {
        let table = self.table;
        let watch = &table.visit.watch;
        let mut look_at = now() + LOOK_AGAIN;
        let mut pause = None;
        loop {
            tokio::select! {
                () = table.gap.notified() => return Ok(()),
                () = self.signs.queued(), if self.making.is_some() => {
                    self.making = None;
                    continue;
                }
                () = table.written.notified(), if self.sending.is_some() => {
                    self.sending = None;
                    continue;
                }
                () = watch.uncertain(), if pause.is_none() => {}
                () = watch.hurried(), if pause.is_some() => {}
                () = sleep_until(Some(look_at)) => {}
            }
            pause = self.look_again(pause).await?;
            look_at = now() + pause.unwrap_or(LOOK_AGAIN);
        }
    }

    /// Tells the room if something has changed. While the database does not answer, nothing can be taken
    /// away and nothing is stored, so the client stays. Returns how long to wait then.
    async fn look_again(&mut self, pause: Option<Duration>) -> Result<Option<Duration>, End> {
        let before = self.level;
        if let Err(error) = self.look().await? {
            tracing::debug!(
                ?error,
                "nobody knows whether somebody may still be on a page"
            );
            let longer = pause.map_or(FIRST_RETRY, |pause| (pause * 2).min(LAST_RETRY));
            return Ok(Some(longer));
        }
        if self.level != before {
            let (peer, level) = (self.table.visit.peer, self.level);
            let letter = ToRoom::Level { peer, level };
            self.table.seat.send(letter).await?;
        }
        Ok(None)
    }
}

fn is_full(updates: &[StoredUpdate]) -> bool {
    let bytes = updates.iter().map(|update| update.as_bytes().len());
    updates.len() >= FULL_ROWS || bytes.sum::<usize>() >= FULL_BYTES
}
