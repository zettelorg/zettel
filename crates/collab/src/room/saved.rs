//! What happens when a save has ended. Only here does anybody hear of an edit.

use std::collections::BTreeMap;

use zettel_doc::engine::{DocEngine, weigh_update};

use super::Room;
use super::io::ReloadReason;
use super::log::{Along, NewRow};
use crate::batch::{BatchOutcome, PeerId, Settled, StoredBatch, StoredRow};
use crate::frames::{LogFrame, ServerFrame};
use crate::position::LogSeq;

/// Peers with the same one get the same frame.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Share {
    after: LogSeq,
    /// Set if some of the entries came from this very socket.
    skip: Option<PeerId>,
    received: u32,
}

impl Share {
    fn has(&self, row: &StoredRow) -> bool {
        row.seq > self.after && row.peer.is_none_or(|peer| self.skip != Some(peer))
    }
}

impl<E: DocEngine> Room<E> {
    pub(super) fn append(&mut self, rows: Vec<NewRow>, along: Along) -> LogSeq {
        for update in rows.iter().map(|row| row.update.as_bytes()) {
            self.document_bytes += update.len();
            // The document has taken it, so it can be read.
            self.grown += weigh_update(update).map_or(update.len(), |weight| weight.bytes);
        }
        self.last_edit = Some(self.now);
        self.log.append(rows, along, self.now)
    }

    pub(super) fn saved(&mut self, outcome: &BatchOutcome) {
        let settled = self.log.settle(outcome, &self.settings.policy);
        // The saver may have taken a batch since, so it has to hear of the next one again.
        self.has_said_ready = false;
        match settled {
            Settled::Ignored | Settled::Again => {}
            Settled::Stored(batch) => {
                self.relay(&batch);
                self.batch_has_ended();
            }
            Settled::Conflict => self.renumber(ReloadReason::Conflict),
            Settled::Ended(why) => self.end(why),
        }
    }

    /// The batch is stored: confirms it to its authors, and shows it to everybody else.
    fn relay(&mut self, batch: &StoredBatch) {
        let stored = self.log.stored();
        let rows: Vec<_> = batch.rows().collect();
        for (share, to) in self.shares(&rows) {
            let entries = rows.iter().filter(|row| share.has(row));
            let entries = entries.map(|row| row.update.clone()).collect();
            // Somebody who read the table may be ahead of what this room has heard of.
            let through = self.log.point(stored.seq().max(share.after));
            self.send_log(
                to,
                LogFrame {
                    through,
                    received: share.received,
                    entries,
                },
            );
        }
        for (id, _) in self.peers.waiting() {
            self.release_document(id, stored, &rows);
        }
        let due = self.now + self.settings.policy.rescue;
        for key in batch.notes_kept() {
            self.notes.start(key, due);
        }
        for (ticket, last) in batch.tickets() {
            self.answer(ticket, Ok(self.log.point(last)));
        }
        self.answer_unchanged();
        self.presence.release(stored);
        for row in &rows {
            let bytes = row.update.as_bytes().len();
            self.settling.saved(bytes, row.seq, self.now);
        }
        if self.peers.is_empty() && batch.tickets().next().is_some() {
            self.settling.is_opened_for_an_edit();
        }
    }

    /// Who gets which part of the batch.
    fn shares(&mut self, rows: &[StoredRow]) -> BTreeMap<Share, Vec<PeerId>> {
        let stored = self.log.stored();
        let mut shares: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (id, live) in self.peers.all_live_mut() {
            let has_more = live.receipts.confirm(stored);
            let share = Share {
                after: live.through(),
                skip: rows.iter().any(|row| row.peer == Some(id)).then_some(id),
                received: live.receipts.confirmed(),
            };
            if has_more || rows.iter().any(|row| share.has(row)) {
                shares.entry(share).or_default().push(id);
            }
        }
        shares
    }

    fn send_log(&mut self, to: Vec<PeerId>, frame: LogFrame) {
        for id in &to {
            if let Some(live) = self.peers.live_mut(*id) {
                live.at = frame.through;
            }
        }
        self.send(to, &ServerFrame::Log(frame));
    }

    /// Tells a socket where it is, without any entry.
    pub(super) fn confirm_only(&mut self, id: PeerId) {
        let Some(live) = self.peers.live_mut(id) else {
            return;
        };
        let frame = LogFrame {
            through: live.at,
            received: live.receipts.confirmed(),
            entries: Vec::new(),
        };
        self.send_log(vec![id], frame);
    }
}
