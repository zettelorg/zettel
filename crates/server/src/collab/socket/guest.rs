//! Somebody on their way to a page, and after that: what the room has to hear of them.
//!
//! The order matters. First a place in the room, which keeps it open. Then what the person may do, looked up
//! again although it was before the upgrade. Only then the first letter of the page. A change of access that
//! comes at any moment is announced to the socket, which has been listening since before the first look.

use std::convert::Infallible;

use axum::body::Bytes;
use tokio::sync::mpsc;
use zettel_api::BodyPoint;
use zettel_collab::frames::{Join, LogFrame, ServerFrame};
use zettel_collab::{
    CatchUp, CloseReason, Entering, Generation, Have, History, LogSeq, Position, Reserve,
    StoredUpdate,
};
use zettel_db::DbError;
use zettel_db::body::LogPage;

use super::{End, Table};
use crate::collab::budgets::LARGE_DOCUMENT;
use crate::collab::memory::{FOR_READERS, Load};
use crate::collab::outbox::Outbox;
use crate::collab::room::{Enter, ToRoom};

/// A part of the log that is smaller than this in both ways was the last one. The room has what came since.
const FULL_ROWS: usize = 500;
const FULL_BYTES: usize = 512 << 10;
/// And none is larger than this, unless it has one entry.
const LARGEST: usize = 1 << 20;

/// A part of the log, with the memory that it takes until the client has it.
pub(super) type Part = (Bytes, Load);

pub(super) struct Guest<'a> {
    table: &'a Table<'a>,
    join: Join,
    /// To the client, before the room says anything.
    parts: mpsc::Sender<Part>,
    /// Everything up to here is with the client, or on its way.
    point: Option<BodyPoint>,
}

/// What the client has already, and the memory for the document if it needs that.
struct Ready {
    have: Have,
    room: Option<Load>,
}

impl<'a> Guest<'a> {
    pub(super) fn new(table: &'a Table<'a>, join: Join, parts: mpsc::Sender<Part>) -> Self {
        Self {
            table,
            point: join.point,
            join,
            parts,
        }
    }

    pub(super) async fn run(mut self, outbox: Outbox) -> End {
        match self.visit(outbox).await {
            Err(end) => end,
        }
    }

    async fn visit(&mut self, outbox: Outbox) -> Result<Infallible, End> {
        let table = self.table;
        let generation = table.seat.opened().await?;
        self.reserve(generation, outbox).await?;
        table.visit.watch.look().await?;
        loop {
            let ready = self.catch_up(generation).await?;
            self.enter(ready).await?;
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
        let owner = self.read(store.client_owner(visit.body, generation, client));
        let reserve = Reserve {
            peer: visit.peer,
            client,
            person: visit.person.clone(),
            stored_owner: owner.await?,
        };
        let letter = ToRoom::Reserve {
            reserve,
            outbox: Box::new(outbox),
        };
        Ok(self.table.seat.send(letter).await?)
    }

    /// Brings the client up to where the room can go on, straight from the log.
    async fn catch_up(&mut self, generation: Generation) -> Result<Ready, End> {
        let visit = self.table.visit;
        let Some(point) = self.point else {
            return self.document(History::NothingToSay).await;
        };
        let view = self.read(visit.rooms.store.log_view(visit.body, point));
        let view = view.await?.ok_or(CloseReason::Gone)?;
        match view.catch_up(Some(point)) {
            CatchUp::After(after) => self.read_log(generation, point, after).await,
            CatchUp::Document(history) => self.document(history).await,
            CatchUp::OtherGeneration => Err(End::Closed(CloseReason::StartedOver)),
        }
    }

    /// Asks the database when it is their turn, and holds the turn no longer than it takes: nobody waits until a client
    /// has read what somebody else needs a turn for.
    async fn read<T>(&self, question: impl Future<Output = Result<T, DbError>>) -> Result<T, End> {
        let visit = self.table.visit;
        // Whoever comes back with a window full of tabs has to wait a moment. An error would only mean that
        // there is no limit.
        let line = visit.rooms.budgets.catch_ups.line(visit.person.user_id);
        let _turn = line.turn().await;
        Ok(question.await.map_err(turned_away)?)
    }

    async fn claim(&self, bytes: usize) -> Result<Load, End> {
        let visit = self.table.visit;
        let most = visit.rooms.pools.moving.most();
        if bytes > most && self.table.seat.has_log() {
            // Nobody knows how much of it is left. A room makes that out when it is opened or settled.
            return Err(End::Closed(CloseReason::Busy));
        }
        if bytes > most {
            let page = visit.body.page_id().0;
            tracing::error!(
                ?page,
                bytes,
                most,
                "a page is too large for this server to send"
            );
            return Err(End::Closed(CloseReason::TooLargeHere));
        }
        let load = visit.rooms.claim_moving(visit.payer(), bytes, FOR_READERS);
        // It is about what other tabs have not read, and not about how many there are.
        load.await
            .map_err(|_shortage| End::Closed(CloseReason::Busy))
    }

    async fn read_log(
        &mut self,
        generation: Generation,
        mut point: BodyPoint,
        mut after: LogSeq,
    ) -> Result<Ready, End> {
        let visit = self.table.visit;
        let through = |point| Ready {
            have: Have::Through(point),
            room: None,
        };
        loop {
            let mut load = self.claim(LARGEST).await?;
            let question = visit.rooms.store.log_after(visit.body, generation, after);
            match self.read(question).await? {
                LogPage::Entries { updates, last } => {
                    after = last.seq;
                    point = Position::new(generation, last).into();
                    let is_last = !is_full(&updates);
                    let frame = ServerFrame::Log(LogFrame {
                        through: point,
                        received: 0,
                        entries: updates,
                    });
                    let frame = frame.encode();
                    load.set(frame.len());
                    // This waits until the part before has gone out. The writer has the other end for as long as
                    // this runs.
                    let sent = self.parts.send((frame, load)).await;
                    sent.map_err(|_gone| End::Left)?;
                    self.point = Some(point);
                    if is_last {
                        return Ok(through(point));
                    }
                }
                LogPage::End => return Ok(through(point)),
                // It was cleaned away meanwhile.
                LogPage::Hole => return self.document(History::NotKnown).await,
            }
        }
    }

    /// The room makes it when the client enters. An account that has not read what is on its way to it waits here,
    /// and keeps nobody else waiting.
    async fn document(&self, history: History) -> Result<Ready, End> {
        Ok(Ready {
            room: Some(self.claim(self.table.seat.bytes()).await?),
            have: Have::Document {
                state_vector: self.join.state_vector.clone(),
                history,
            },
        })
    }

    async fn enter(&self, Ready { have, room }: Ready) -> Result<(), End> {
        let table = self.table;
        let visit = table.visit;
        // Nobody who has a turn here waits for anything but the room.
        let turn = if room.is_some() && table.seat.bytes() >= LARGE_DOCUMENT {
            let line = &visit.rooms.budgets.documents_of_page;
            // An error would only mean that there is no limit.
            line.line(visit.body.page_id()).turn().await.ok()
        } else {
            None
        };
        let entering = Entering {
            peer: visit.peer,
            level: visit.watch.level(),
            have,
        };
        let enter = Enter {
            entering,
            room,
            turn,
        };
        table.seat.send(ToRoom::Enter(Box::new(enter))).await?;
        // While somebody joins, the room only takes rights away. What was given meanwhile has to be said again.
        table.forget_level();
        Ok(table.tell_level().await?)
    }

    /// Tells the room what somebody on the page may do, whenever that changes. Returns when they have to catch up
    /// again.
    async fn stay(&self) -> Result<(), End> {
        let table = self.table;
        loop {
            tokio::select! {
                () = table.gap.notified() => return Ok(()),
                () = table.visit.watch.level_changes(|level| table.has_told(level)) => {}
            }
            table.tell_level().await?;
        }
    }
}

/// For somebody who is not on the page yet: they come again when the database does.
fn turned_away(error: DbError) -> CloseReason {
    tracing::warn!(error = ?anyhow::Error::from(error), "somebody cannot open a page now");
    CloseReason::Restarting
}

fn is_full(updates: &[StoredUpdate]) -> bool {
    let bytes = updates.iter().map(|update| update.as_bytes().len());
    updates.len() >= FULL_ROWS || bytes.sum::<usize>() >= FULL_BYTES
}
