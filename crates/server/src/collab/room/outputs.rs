//! Doing what a room asks for.

use std::sync::Arc;

use axum::body::Bytes;
use uuid::Uuid;
use zettel_api::{BodyPoint, UserId};
use zettel_collab::{
    CloseReason, EditRefused, EditTicket, Input, Output, PeerId, Position, ReloadReason,
    SettleWish, StartOverReason,
};
use zettel_doc::engine::LoadError;

use super::live::Live;
use super::{End, jobs};
use crate::collab::damage::mark_unreadable;

impl Live {
    /// None of it waits for anything. What takes long becomes a job.
    pub(super) fn carry_out(&mut self, output: Output) -> Result<(), End> {
        match output {
            Output::Send { to, frame } => {
                let readers = to.len();
                to.into_iter()
                    .for_each(|peer| self.send(peer, &frame, readers));
            }
            Output::Close { peer, why } => self.hang_up(peer, why),
            Output::JoinGap(peer) => self.join_gap(peer),
            Output::Ready => self.saved.ready(),
            Output::StopReading(account) => self.read(account, false),
            Output::ReadAgain(account) => self.read(account, true),
            Output::SaveLost => {
                tracing::error!(page = ?self.page(), "a save has never ended, and goes again");
            }
            Output::Settle(wish) => self.settle(wish),
            Output::NewClient(account) => {
                let page = self.handle.body.page_id();
                self.rooms.budgets.new_client(account, page, self.time());
                self.look_at_allowances();
            }
            Output::Strike(account) => {
                self.rooms.budgets.strike(account, self.time());
                self.look_at_allowances();
            }
            Output::Repeated { account, bytes } => {
                if !self.rooms.budgets.repeat(account, bytes, self.time()) {
                    self.hang_up_all_of(account);
                }
            }
            Output::PutBack { account, bytes } => self.put_back(account, bytes),
            Output::Answer { ticket, result } => self.answer(ticket, result),
            Output::Reload(why) => self.reload(&why),
            Output::Unreadable(error) => self.unreadable(error),
            Output::StartOver { reason, from } => self.start_over(reason, from),
            Output::Evict if self.rooms.registry.close(&self.handle) => return Err(End::Evicted),
            // Somebody has just come. The room says so again later.
            Output::Evict => {}
            Output::Over(why) => return Err(End::Over(why)),
        }
        Ok(())
    }

    fn page(&self) -> Uuid {
        self.handle.body.page_id().0
    }

    fn send(&mut self, id: PeerId, frame: &Bytes, readers: usize) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let sent = if readers > 1 {
            peer.outbox.share(frame.clone())
        } else {
            peer.outbox.send(frame.clone(), &mut self.unread)
        };
        if sent.is_err() {
            // The socket ends by itself, and says why.
            self.forget(id);
            self.next.push_back(Input::Leave(id));
        }
    }

    fn join_gap(&self, peer: PeerId) {
        if let Some(peer) = self.peers.get(&peer) {
            peer.outbox.join_gap();
        }
    }

    /// Whether anything more is read from the sockets that an account has here.
    fn read(&mut self, account: UserId, is_reading: bool) {
        if is_reading {
            self.not_read.remove(&account);
        } else {
            self.not_read.insert(account);
        }
        let theirs = self.peers.values().filter(|peer| peer.account == account);
        theirs.for_each(|peer| peer.outbox.read(is_reading));
    }

    fn put_back(&mut self, account: UserId, bytes: usize) {
        let (budgets, now) = (&self.rooms.budgets, self.time());
        if !self.accounts.log(account, bytes, budgets, now) {
            self.hang_up_all_of(account);
        }
    }

    /// One of its budgets is used up.
    fn hang_up_all_of(&mut self, account: UserId) {
        let theirs = self
            .peers
            .iter()
            .filter(|(_, peer)| peer.account == account);
        for id in theirs.map(|(id, _)| *id).collect::<Vec<_>>() {
            self.hang_up(id, CloseReason::Busy);
            self.next.push_back(Input::Leave(id));
        }
    }

    fn answer(&mut self, ticket: EditTicket, result: Result<BodyPoint, EditRefused>) {
        if let Some(reply) = self.answers.remove(&ticket) {
            // Whoever asked may have gone. What they asked for is done all the same.
            let _ = reply.send(result);
        }
    }

    fn settle(&mut self, wish: SettleWish) {
        let (rooms, handle) = (Arc::clone(&self.rooms), Arc::clone(&self.handle));
        self.jobs
            .spawn(jobs::settle(rooms, handle, self.generation, wish));
    }

    fn reload(&mut self, why: &ReloadReason) {
        let page = self.page();
        match why {
            // A change of the server was refused after a part of it was made.
            ReloadReason::Undo => tracing::debug!(?page, "a page is read again"),
            // Somebody has sent something that no editor makes.
            ReloadReason::Fault(fault) => tracing::warn!(?page, %fault, "a page is read again"),
            ReloadReason::Diverged
            | ReloadReason::Conflict
            | ReloadReason::Passed
            | ReloadReason::Late
            | ReloadReason::LeftOut(_) => tracing::error!(?page, ?why, "a page is read again"),
        }
        let (rooms, handle) = (Arc::clone(&self.rooms), Arc::clone(&self.handle));
        self.jobs
            .spawn(jobs::reload(rooms, handle, self.generation));
    }

    /// The room ends after this, so it is not one of its jobs.
    fn unreadable(&self, error: LoadError) {
        let (rooms, handle) = (Arc::clone(&self.rooms), Arc::clone(&self.handle));
        let generation = self.generation;
        self.rooms.background.spawn(async move {
            mark_unreadable(&rooms, handle.body, generation, &error).await;
        });
    }

    fn start_over(&mut self, reason: StartOverReason, from: BodyPoint) {
        tracing::info!(page = ?self.page(), ?reason, "a page gets a new document");
        let (rooms, handle) = (Arc::clone(&self.rooms), Arc::clone(&self.handle));
        let from = Position::from(from);
        self.jobs
            .spawn(jobs::start_over(rooms, handle, reason, from));
    }
}
