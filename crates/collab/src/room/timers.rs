//! What happens when nothing happens.

use std::time::Instant;

use zettel_api::{PageServerMessage, StorageState, UserId};
use zettel_doc::engine::{AwarenessUpdate, DocEngine};

use super::io::Output;
use super::{Body, FINE, Room};
use crate::batch::{PeerId, Unsaved};
use crate::frames::ServerFrame;

/// Whether edits can be stored, by what the server says and by how long they wait.
#[derive(Debug)]
pub(super) struct Storage {
    pub(super) server: StorageState,
    /// What everybody was told last.
    pub(super) told: StorageState,
}

impl Default for Storage {
    fn default() -> Self {
        Self {
            server: FINE,
            told: FINE,
        }
    }
}

impl<E: DocEngine> Room<E> {
    /// The time to send [`Input::Deadline`](super::Input::Deadline), or something else before it.
    /// `None` when there is nothing to wait for.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        if matches!(self.body, Body::Over(_)) {
            return None;
        }
        let policy = &self.settings.policy;
        let with_document = [
            self.notes.deadline(),
            self.start_over_deadline(),
            self.settling
                .deadline(self.peers.is_empty(), self.now, policy),
            self.evict_at(),
            self.whole_until(),
        ];
        let always = [
            self.late_at().filter(|at| *at > self.now),
            self.save_check_at,
            self.silent_at(),
            self.presence.deadline(self.now, policy.presence_every),
        ];
        let with_document = with_document.into_iter().filter(|_| !self.is_waiting());
        with_document.chain(always).flatten().min()
    }

    /// Does everything that is due. It runs after each input.
    pub(super) fn tick(&mut self) {
        if matches!(self.body, Body::Over(_)) {
            return;
        }
        self.check_save();
        self.check_storage();
        self.forget_whole();
        self.put_back_due();
        if !self.is_waiting() {
            self.advance_start_over();
        }
        if !self.is_waiting() {
            self.settle();
        }
        self.send_presence();
        self.break_silence();
        self.say_ready();
        self.slow_down();
        self.evict();
    }

    fn settle(&mut self) {
        let is_empty = self.peers.is_empty();
        let wish = self
            .settling
            .wish(is_empty, self.now, &self.settings.policy);
        self.out.extend(wish.map(Output::Settle));
    }

    fn say_ready(&mut self) {
        let is_ready = self.log.slot().is_ready();
        if is_ready && !self.has_said_ready {
            self.out.push(Output::Ready);
        }
        self.has_said_ready = is_ready;
    }

    /// Whoever takes a batch has to say how it ended. If that never happens, the page would never be
    /// saved again. So a batch that is out for too long comes back, and goes again.
    ///
    /// The saver takes batches without telling the room, so this looks from time to time for as long as
    /// anything is unsaved.
    fn check_save(&mut self) {
        let limit = self.settings.policy.save_lost;
        if self.log.is_all_stored() {
            self.save_check_at = None;
            return;
        }
        if self.save_check_at.is_some_and(|at| at > self.now) {
            return;
        }
        self.save_check_at = Some(self.now + limit / 2);
        let then = self.now.checked_sub(limit);
        if then.is_some_and(|then| self.log.slot().take_back(then)) {
            self.has_said_ready = false;
            self.out.push(Output::SaveLost);
        }
    }

    /// Stops reading from whoever is far ahead of the saves, and goes on when they have caught up.
    fn slow_down(&mut self) {
        let policy = &self.settings.policy;
        let mut shares = self.log.slot().shares();
        for (account, share) in self.deferred.shares() {
            shares.entry(*account).or_default().add(*share);
        }
        let is_over = |share: &Unsaved, part: usize| {
            share.rows * part >= policy.share_rows_read
                || share.bytes * part >= policy.share_bytes_read
        };
        let ahead = shares.iter().filter(|(_, share)| is_over(share, 1));
        let ahead = ahead.map(|(account, _)| *account);
        let ahead: Vec<_> = ahead.filter(|who| !self.not_read.contains(who)).collect();
        let is_slow = |who: &UserId| shares.get(who).is_some_and(|share| is_over(share, 2));
        let done: Vec<_> = self
            .not_read
            .iter()
            .filter(|who| !is_slow(who))
            .copied()
            .collect();
        for account in ahead {
            self.not_read.insert(account);
            self.out.push(Output::StopReading(account));
        }
        for account in done {
            self.not_read.remove(&account);
            self.out.push(Output::ReadAgain(account));
        }
    }

    /// When the oldest unsaved edit has waited so long that people should know.
    fn late_at(&self) -> Option<Instant> {
        let oldest = self.log.slot().oldest()?;
        Some(oldest + self.settings.policy.storage_late)
    }

    fn check_storage(&mut self) {
        let is_late = self.late_at().is_some_and(|at| at <= self.now);
        let state = if is_late {
            StorageState::Degraded
        } else {
            self.storage.server
        };
        if state != self.storage.told {
            self.storage.told = state;
            let to = self.live_ids();
            let message = PageServerMessage::Storage { state };
            self.send(to, &ServerFrame::Message(message));
        }
    }

    fn live_ids(&self) -> Vec<PeerId> {
        self.peers.all_live().map(|(id, _, _)| id).collect()
    }

    /// Everybody gets the same message, except that nobody is told about themselves.
    fn send_presence(&mut self) {
        let every = self.settings.policy.presence_every;
        let due = self.presence.deadline(self.now, every);
        if due.is_none_or(|due| due > self.now) {
            return;
        }
        let changed = self.presence.take_changed(self.now);
        let is_changed = |client| changed.iter().any(|entry| entry.client() == client);
        let live = self.peers.all_live().map(|(id, peer, _)| (id, peer.client));
        let (own, others): (Vec<_>, Vec<_>) = live.partition(|(_, client)| is_changed(*client));
        for (id, client) in own {
            let entries = changed.iter().filter(|entry| entry.client() != client);
            self.send_entries(
                vec![id],
                AwarenessUpdate {
                    entries: entries.cloned().collect(),
                },
            );
        }
        let to = others.into_iter().map(|(id, _)| id).collect();
        self.send_entries(to, AwarenessUpdate { entries: changed });
    }

    fn send_entries(&mut self, to: Vec<PeerId>, update: AwarenessUpdate) {
        if !update.entries.is_empty() {
            self.send(to, &ServerFrame::Awareness(update));
        }
    }

    fn silent_at(&self) -> Option<Instant> {
        let last = self.peers.all_live().map(|(_, _, live)| live.last_sent);
        Some(last.min()? + self.settings.policy.silence)
    }

    /// Pages cannot see pings, so a socket that gets nothing for a while gets an empty Log.
    fn break_silence(&mut self) {
        let (now, silence) = (self.now, self.settings.policy.silence);
        let live = self.peers.all_live();
        let silent = live.filter(|(_, _, live)| live.last_sent + silence <= now);
        for id in silent.map(|(id, _, _)| id).collect::<Vec<_>>() {
            self.confirm_only(id);
        }
    }

    /// Whether nobody is here, and everything that was taken is saved. Such a room can be dropped at any moment,
    /// without waiting for [`Output::Evict`], when others need its memory. What was still to be made of the page
    /// can be told from what is stored.
    #[must_use]
    pub fn may_go(&self) -> bool {
        self.peers.is_empty()
            && !self.is_waiting()
            && self.starting_over.is_open()
            && self.log.is_all_stored()
            && !self.notes.is_waiting()
    }

    /// Whether nothing is to be made of the page any more: see [`Output::Settle`].
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.settling.is_done(&self.settings.policy)
    }

    /// When a room that nobody is in goes by itself. Never with something unsaved or unfinished.
    fn evict_at(&self) -> Option<Instant> {
        let is_done = self.may_go() && self.is_settled();
        is_done.then(|| self.empty_since + self.settings.policy.empty)
    }

    fn evict(&mut self) {
        if self.evict_at().is_some_and(|at| at <= self.now) {
            self.empty_since = self.now;
            self.out.push(Output::Evict);
        }
    }
}
