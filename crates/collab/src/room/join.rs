//! Coming to the page: a place, then what was missed, then `ready`.

use std::time::{Duration, Instant};

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint, PageServerMessage};
use zettel_doc::engine::{ClientId, DiffError, DocEngine};

use super::io::{Entering, Have, Output, ReloadReason, Reserve};
use super::log::Stored;
use super::peers::{Live, Peer, Stage, Waiting};
use super::receipts::Receipts;
use super::{Body, FINE, LARGE_FRAME, Room};
use crate::batch::{PeerId, StoredRow};
use crate::catch_up::History;
use crate::close::CloseReason;
use crate::document::Whole;
use crate::frames::{DocumentFrame, LogFrame, ServerFrame};
use crate::update::StateVector;

/// How long the whole document is kept for others who come. After a restart they come within a second or two.
const KEEP_WHOLE: Duration = Duration::from_secs(5);

impl<E: DocEngine> Room<E> {
    pub(super) fn reserve(&mut self, reserve: Reserve) {
        let Reserve {
            peer,
            client,
            person,
            stored_owner,
        } = reserve;
        let refuse = |why| Output::Close { peer, why };
        // An id in the document that belongs to nobody is the server's own, of now or of earlier.
        if stored_owner.is_none() && !self.claims.knows(client) {
            match self.is_in_document(client) {
                Some(false) => {}
                Some(true) => return self.out.push(refuse(CloseReason::ClientIdTaken)),
                None => return self.out.push(refuse(CloseReason::Restarting)),
            }
        }
        let account = person.user_id;
        match self.claims.reserve(client, account, stored_owner, peer) {
            Err(_) => return self.out.push(refuse(CloseReason::ClientIdTaken)),
            // Usually a connection that broke without anybody noticing yet.
            Ok(Some(older)) => self.close(older, CloseReason::ClientIdTaken),
            Ok(None) => {}
        }
        let stage = Stage::Reserved {
            gaps: 0,
            level: None,
        };
        self.peers.insert(
            peer,
            Peer {
                client,
                person,
                stage,
            },
        );
    }

    /// `None` when the document could not say, and is loaded again.
    fn is_in_document(&mut self, client: ClientId) -> Option<bool> {
        match self.document()?.has_client(client) {
            Ok(is_there) => Some(is_there),
            Err(fault) => {
                self.reload(ReloadReason::Fault(fault));
                None
            }
        }
    }

    pub(super) fn enter(&mut self, entering: Entering) {
        let Entering { peer, level, have } = entering;
        let stage = self.peers.get(peer).map(|peer| &peer.stage);
        let Some(Stage::Reserved { gaps, level: told }) = stage else {
            return;
        };
        let gaps = *gaps;
        // A right that was taken away while this was being checked stays away. If it was given back
        // since, somebody says so.
        let level = told.map_or(level, |told| level.min(told));
        match have {
            Have::Through(at) if self.log.is_passed_by(at) => self.passed(peer),
            Have::Through(at) => match self.log.since(at) {
                Some(rows) => self.go_live(peer, level, at, &rows),
                None => self.gap(peer, gaps + 1, level),
            },
            Have::Document {
                state_vector,
                history,
            } => self.send_or_keep_document(peer, level, &state_vector, history),
        }
    }

    /// Nobody could ever join, for this room does not find out by itself before it saves something. If a batch
    /// is out, that ends as a conflict, and the numbers in it cannot change before.
    fn passed(&mut self, peer: PeerId) {
        if self.log.slot().is_out() {
            self.close(peer, CloseReason::Restarting);
        } else {
            self.renumber(ReloadReason::Passed);
        }
    }

    fn gap(&mut self, id: PeerId, gaps: u8, level: AccessLevel) {
        if gaps > self.settings.policy.join_gaps {
            return self.close(id, CloseReason::Busy);
        }
        if let Some(peer) = self.peers.get_mut(id) {
            let level = Some(level);
            peer.stage = Stage::Reserved { gaps, level };
            self.out.push(Output::JoinGap(id));
        }
    }

    fn send_or_keep_document(
        &mut self,
        id: PeerId,
        level: AccessLevel,
        to: &StateVector,
        history: History,
    ) {
        let head = self.log.head();
        let stored = self.log.stored();
        let Some(document) = self.document() else {
            return;
        };
        let is_whole = to.is_nothing() && history == History::NothingToSay;
        if let Some(whole) = document.whole().filter(|_| is_whole && stored.covers(head)) {
            let Whole { frame, through, .. } = whole.clone();
            self.out.push(Output::Send {
                to: vec![id],
                frame,
            });
            return self.go_live(id, level, through, &[]);
        }
        let made = document
            .difference(to)
            .and_then(|update| Ok((update, document.state_vector()?)));
        let (update, state_vector) = match made {
            Ok(made) => made,
            Err(DiffError::StateVector(_)) => return self.close(id, CloseReason::Invalid),
            Err(DiffError::Fault(fault)) => {
                self.close(id, CloseReason::Restarting);
                return self.reload(ReloadReason::Fault(fault));
            }
        };
        // It is kept until all of it is stored, which can take as long as an outage.
        let bytes = update.as_bytes().len() + state_vector.as_bytes().len();
        let account = self.peers.get(id).map(Peer::account);
        let has_room = account.is_some_and(|account| self.has_room_for(account, bytes));
        if !self.log.stored().covers(head) && !has_room {
            return self.close(id, CloseReason::Busy);
        }
        let waiting = Waiting {
            level,
            head,
            history,
            state_vector,
            update,
            is_whole,
        };
        if let Some(peer) = self.peers.get_mut(id) {
            peer.stage = Stage::Waiting(waiting);
        }
        self.release_document(id, self.log.stored(), &[]);
    }

    /// Sends the document that somebody waits for, if all of it is stored now. `rows` is what has just
    /// been stored: entries that came after the document was made may be among them.
    pub(super) fn release_document(&mut self, id: PeerId, stored: Stored, rows: &[StoredRow]) {
        let Some(peer) = self.peers.get_mut(id) else {
            return;
        };
        let stage = std::mem::replace(
            &mut peer.stage,
            Stage::Reserved {
                gaps: 0,
                level: None,
            },
        );
        let waiting = match stage {
            Stage::Waiting(waiting) if stored.covers(waiting.head) => waiting,
            Stage::Waiting(_) | Stage::Reserved { .. } | Stage::Live(_) => {
                peer.stage = stage;
                return;
            }
        };
        let through = self.log.point(waiting.head);
        let frame = ServerFrame::Document(DocumentFrame {
            history: waiting.history,
            through,
            state_vector: waiting.state_vector,
            update: waiting.update,
        });
        let frame = frame.encode();
        if waiting.is_whole && waiting.head == self.log.head() {
            self.keep_whole(&frame, through);
        }
        self.out.push(Output::Send {
            to: vec![id],
            frame,
        });
        let after = rows.iter().filter(|row| row.seq > waiting.head);
        let after: Vec<_> = after.cloned().collect();
        self.go_live(id, waiting.level, through, &after);
    }

    fn keep_whole(&mut self, frame: &Bytes, through: BodyPoint) {
        let whole = Whole {
            frame: frame.clone(),
            through,
            until: self.now + KEEP_WHOLE,
        };
        if whole.frame.len() > LARGE_FRAME
            && let Some(document) = self.document()
        {
            document.set_whole(Some(whole));
        }
    }

    /// Until when the whole document is kept, if it is.
    pub(super) fn whole_until(&self) -> Option<Instant> {
        self.whole().map(|whole| whole.until)
    }

    pub(super) fn whole(&self) -> Option<&Whole> {
        match &self.body {
            Body::Open(document) => document.whole(),
            Body::Reloading(_) | Body::Over(_) => None,
        }
    }

    pub(super) fn forget_whole(&mut self) {
        if self.whole_until().is_some_and(|until| until <= self.now)
            && let Some(document) = self.document()
        {
            document.set_whole(None);
        }
    }

    /// The last step: the entries after `at`, and then everything goes to this socket too. The
    /// entries of the same person, and of the same client on an older socket, are among them.
    fn go_live(&mut self, id: PeerId, level: AccessLevel, at: BodyPoint, rows: &[StoredRow]) {
        let through = rows.last().map_or(at, |row| self.log.point(row.seq));
        let live = Live {
            level,
            at: through,
            receipts: Receipts::new(),
            rescue: None,
            last_sent: self.now,
        };
        if let Some(peer) = self.peers.get_mut(id) {
            peer.stage = Stage::Live(live);
        }
        if !rows.is_empty() {
            let frame = ServerFrame::Log(LogFrame {
                through,
                received: 0,
                entries: rows.iter().map(|row| row.update.clone()).collect(),
            });
            self.send(vec![id], &frame);
        }
        let level = self.shown_level(level);
        self.tell(id, PageServerMessage::Ready { level });
        let state = self.storage.told;
        if state != FINE {
            self.tell(id, PageServerMessage::Storage { state });
        }
        if let Some(everyone) = self.presence.everyone() {
            self.send(vec![id], &ServerFrame::Awareness(everyone));
        }
    }
}
