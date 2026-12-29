//! Taking an update, or not.

use zettel_api::{AccessLevel, EditRefusal, PageServerMessage, UserId};
use zettel_doc::engine::{
    Applied, ApplyError, AwarenessUpdate, ClientId, DocEngine, Fault, Refusal,
};

use super::io::{Allowance, Output, ReloadReason};
use super::peers::Peer;
use super::unseen::Taken;
use super::work::Payer;
use super::{Body, Room};
use crate::batch::PeerId;
use crate::close::CloseReason;
use crate::frames::{FrameError, Rescue};
use crate::position::LogSeq;
use crate::update::{OriginalUpdate, trimmed};

/// What becomes of a socket after its update was refused. `None`: it stays open for reading.
fn close_after(reason: EditRefusal) -> Option<CloseReason> {
    match reason {
        EditRefusal::NotAllowed | EditRefusal::Paused => None,
        EditRefusal::UpdateTooLarge | EditRefusal::DocumentFull => Some(CloseReason::TooLarge),
        EditRefusal::Invalid => Some(CloseReason::Invalid),
    }
}

fn reason_for(refusal: &Refusal) -> EditRefusal {
    match refusal {
        Refusal::UpdateTooLarge { .. } | Refusal::TooManyStructs { .. } => {
            EditRefusal::UpdateTooLarge
        }
        Refusal::DocumentTooLarge { .. } | Refusal::TooManyBlocks { .. } => {
            EditRefusal::DocumentFull
        }
        // The page takes nobody new until it has started over.
        Refusal::TooManyClients { .. } => EditRefusal::NotAllowed,
        Refusal::WouldWait
        | Refusal::OtherClient { .. }
        | Refusal::Malformed(_)
        | Refusal::Unsupported(_)
        | Refusal::OtherRoot(_)
        | Refusal::NestedTooDeeply { .. }
        | Refusal::NumberInMark(_)
        | Refusal::Undecodable(_) => EditRefusal::Invalid,
    }
}

fn reason_for_fault(fault: &Fault) -> EditRefusal {
    match fault {
        Fault::DocumentTooLarge { .. } => EditRefusal::DocumentFull,
        Fault::Unusable | Fault::Failed(_) | Fault::NestedTooDeeply { .. } | Fault::Panicked(_) => {
            EditRefusal::Invalid
        }
    }
}

impl<E: DocEngine> Room<E> {
    pub(super) fn bad_frame(&mut self, id: PeerId, error: &FrameError) {
        if let FrameError::UpdateTooLarge(_) = error {
            // The browser is told which edit it was, and shows it.
            self.refuse(id, EditRefusal::UpdateTooLarge);
        } else {
            self.close(id, error.close_reason());
        }
    }

    /// Why this peer may not edit now, if so.
    pub(super) fn objection(&self, id: PeerId) -> Option<EditRefusal> {
        let peer = self.peers.get(id)?;
        if !peer.live()?.can_edit() {
            return Some(EditRefusal::NotAllowed);
        }
        let allowance = self.allowances.get(&peer.account());
        let is_paused = match allowance.copied().unwrap_or(Allowance::Everything) {
            Allowance::Everything => false,
            Allowance::KnownClients => self.claims.is_unused(peer.client),
            Allowance::Full => return Some(EditRefusal::DocumentFull),
            Allowance::Reading => true,
        };
        let has_numbers = self.log.head() < LogSeq::LAST_FOR_EDITS;
        (is_paused || !has_numbers).then_some(EditRefusal::Paused)
    }

    pub(super) fn update(&mut self, id: PeerId, update: OriginalUpdate) {
        let takes_updates = self.starting_over.takes_updates();
        let Some(live) = self.peers.live_mut(id) else {
            return;
        };
        // It is about this update, whatever becomes of that.
        let rescue = live.rescue.take();
        if live.receipts.next().is_none() {
            return;
        }
        if !takes_updates {
            return live.receipts.miss();
        }
        let Some(account) = self.peers.get(id).map(Peer::account) else {
            return;
        };
        if let Some(reason) = self.objection(id) {
            // The room has it, whoever may write now. A refusal would say that it is not stored, and
            // the browser would show stored text as lost.
            if self.log.has(&update) {
                return self.repeated(id, account, update.as_bytes().len());
            }
            return self.refuse(id, reason);
        }
        let policy = &self.settings.policy;
        let is_too_much = self.work.is_too_much(account, self.now, policy);
        if is_too_much || !self.has_room_for(account, update.as_bytes().len()) {
            return self.close(id, CloseReason::Busy);
        }
        self.apply(id, update, rescue);
    }

    /// Counts what a small update has made the server read. See [`Work`](super::work::Work).
    pub(super) fn charge(&mut self, account: UserId, bytes: usize) {
        let mut payer = Payer {
            account,
            work: &mut self.work,
            policy: &self.settings.policy,
            now: self.now,
            out: &mut self.out,
        };
        payer.charge(bytes);
    }

    fn apply(&mut self, id: PeerId, update: OriginalUpdate, rescue: Option<Rescue>) {
        let Some(peer) = self.peers.get(id) else {
            return;
        };
        let (client, account) = (peer.client, peer.account());
        let Body::Open(document) = &mut self.body else {
            return;
        };
        // What stands on the page where the update writes is read for an update that puts a text back,
        // and its account pays for each time before the page is read.
        let payer = Payer {
            account,
            work: &mut self.work,
            policy: &self.settings.policy,
            now: self.now,
            out: &mut self.out,
        };
        let mut pays = payer.for_looks(self.document_bytes);
        let is_rescue = rescue.is_some();
        let added = is_rescue.then(|| document.added_text(&update, client, &mut pays));
        let bytes = update.as_bytes().len();
        let applied = document.apply(&update, client);
        let taken = |cleanup: Option<Vec<u8>>| Taken {
            peer: id,
            client,
            account,
            update: update.on_its_own(),
            cleanup: cleanup.map(|update| OriginalUpdate::new(trimmed(update))),
            added: added.unwrap_or_default(),
            rescue,
        };
        match applied {
            // It is stored although the document had all of it: "Saved" is also said about what it
            // erased.
            Ok(Applied::Unchanged { erased }) if self.has_consequences(&erased) => {
                self.follow_up(taken(None), Vec::new(), &erased);
            }
            Ok(Applied::Unchanged { .. }) => self.repeated(id, account, bytes),
            Ok(Applied::Changed {
                cleanup,
                unseen,
                erased,
            }) => self.follow_up(taken(cleanup), unseen, &erased),
            Err(ApplyError::Refused(refusal)) => self.refuse(id, reason_for(&refusal)),
            Err(ApplyError::Fault(fault)) => {
                self.broken_by(id, account, fault);
            }
        }
    }

    /// Whatever the fault, this update is the one that broke the document. Only its sender goes.
    pub(super) fn broken_by(&mut self, id: PeerId, account: UserId, fault: Fault) {
        self.refuse(id, reason_for_fault(&fault));
        self.close(id, CloseReason::Invalid);
        self.out.push(Output::Strike(account));
        self.reload(ReloadReason::Fault(fault));
    }

    /// The update brought nothing new. It is stored when all that the document holds now is.
    fn repeated(&mut self, id: PeerId, account: UserId, bytes: usize) {
        let head = self.log.head();
        let stored = self.log.stored();
        let Some(live) = self.peers.live_mut(id) else {
            return;
        };
        live.receipts.take(head);
        let is_allowed = live.receipts.repeat(bytes, &self.settings.policy);
        if live.receipts.confirm(stored) {
            self.confirm_only(id);
        }
        self.out.push(Output::Repeated { account, bytes });
        if !is_allowed {
            // It was told how far it is, so whoever is honest comes back with less to repeat.
            self.close(id, CloseReason::Busy);
        }
    }

    /// Takes nothing from this socket any more, from this update on. The ones before it are stored
    /// and confirmed as usual.
    pub(super) fn refuse(&mut self, id: PeerId, reason: EditRefusal) {
        let Some(live) = self.peers.live_mut(id) else {
            return;
        };
        let Some(first) = live.receipts.next() else {
            return;
        };
        live.receipts.refuse();
        self.tell(id, PageServerMessage::Refused { first, reason });
        if let Some(why) = close_after(reason) {
            self.close(id, why);
        }
    }

    pub(super) fn rescue(&mut self, id: PeerId, rescue: Rescue) {
        if let Some(live) = self.peers.live_mut(id) {
            live.rescue = Some(rescue);
        }
    }

    pub(super) fn cursor(&mut self, id: PeerId, update: &AwarenessUpdate) {
        let Some(peer) = self.peers.get(id) else {
            return;
        };
        // A browser also repeats what it has heard of others.
        let mut own = update.entries.iter();
        let Some(entry) = own.find(|entry| entry.client() == peer.client) else {
            return;
        };
        let needs = peer.live().and_then(|live| live.receipts.needs());
        let most_bytes = self.settings.policy.cursor_bytes;
        self.presence.offer(entry, &peer.person, needs, most_bytes);
    }

    /// Whether the editor of this client is there to put back its own text.
    pub(super) fn can_rescue(&self, client: ClientId) -> bool {
        let mut live = self.peers.all_live();
        live.any(|(_, peer, live)| {
            peer.client == client && self.shown_level(live.level) >= AccessLevel::Edit
        })
    }
}
