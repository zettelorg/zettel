//! The sockets that are on the page.

use std::collections::BTreeMap;
use std::time::Instant;

use zettel_api::{AccessLevel, BodyPoint, PresentPerson, UserId};
use zettel_doc::engine::ClientId;

use super::receipts::Receipts;
use crate::batch::PeerId;
use crate::catch_up::History;
use crate::frames::Rescue;
use crate::position::{LogSeq, Position};
use crate::update::{Difference, StateVector};

/// The document as it was when somebody joined. It is sent when all of it is stored.
#[derive(Debug)]
pub(crate) struct Waiting {
    pub(crate) level: AccessLevel,
    /// Everything up to here is in it.
    pub(crate) head: LogSeq,
    pub(crate) history: History,
    pub(crate) state_vector: StateVector,
    pub(crate) update: Difference,
    /// It is the whole document, and good for everybody who has nothing.
    pub(crate) is_whole: bool,
}

/// Somebody who is caught up and may send.
#[derive(Debug)]
pub(crate) struct Live {
    pub(crate) level: AccessLevel,
    /// What was sent to them goes up to here.
    pub(crate) at: BodyPoint,
    pub(crate) receipts: Receipts,
    /// What it says that its next update puts back.
    pub(crate) rescue: Option<Rescue>,
    pub(crate) last_sent: Instant,
}

impl Live {
    pub(crate) fn through(&self) -> LogSeq {
        Position::from(self.at).seq
    }

    pub(crate) fn can_edit(&self) -> bool {
        self.level >= AccessLevel::Edit
    }
}

#[derive(Debug)]
pub(crate) enum Stage {
    /// Has a place and a client id. What it may see is being checked, or it is reading the log.
    Reserved {
        gaps: u8,
        /// What it was told to be meanwhile. The check may have begun before that.
        level: Option<AccessLevel>,
    },
    Waiting(Waiting),
    Live(Live),
}

#[derive(Debug)]
pub(crate) struct Peer {
    pub(crate) client: ClientId,
    pub(crate) person: PresentPerson,
    pub(crate) stage: Stage,
}

impl Peer {
    pub(crate) fn account(&self) -> UserId {
        self.person.user_id
    }

    fn waiting_bytes(&self) -> usize {
        match &self.stage {
            Stage::Waiting(waiting) => {
                waiting.update.as_bytes().len() + waiting.state_vector.as_bytes().len()
            }
            Stage::Live(live) => {
                let rescue = live.rescue.as_ref().map(Rescue::bytes);
                rescue.unwrap_or(0) + live.receipts.held()
            }
            Stage::Reserved { .. } => 0,
        }
    }

    pub(crate) fn live(&self) -> Option<&Live> {
        match &self.stage {
            Stage::Live(live) => Some(live),
            Stage::Reserved { .. } | Stage::Waiting(_) => None,
        }
    }

    pub(crate) fn live_mut(&mut self) -> Option<&mut Live> {
        match &mut self.stage {
            Stage::Live(live) => Some(live),
            Stage::Reserved { .. } | Stage::Waiting(_) => None,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Peers(BTreeMap<PeerId, Peer>);

impl Peers {
    pub(crate) fn insert(&mut self, id: PeerId, peer: Peer) {
        self.0.insert(id, peer);
    }

    pub(crate) fn remove(&mut self, id: PeerId) -> Option<Peer> {
        self.0.remove(&id)
    }

    pub(crate) fn get(&self, id: PeerId) -> Option<&Peer> {
        self.0.get(&id)
    }

    pub(crate) fn get_mut(&mut self, id: PeerId) -> Option<&mut Peer> {
        self.0.get_mut(&id)
    }

    pub(crate) fn live_mut(&mut self, id: PeerId) -> Option<&mut Live> {
        self.0.get_mut(&id)?.live_mut()
    }

    /// The memory that their sockets keep because they wait, or are about to put something back.
    pub(crate) fn held_for(&self, account: UserId) -> usize {
        let theirs = self.0.values().filter(|peer| peer.account() == account);
        theirs.map(Peer::waiting_bytes).sum()
    }

    pub(crate) fn held(&self) -> usize {
        let peers = self.0.values();
        let bytes = |peer: &Peer| {
            3 * size_of::<(PeerId, Peer)>() + peer.person.name.as_str().len() + peer.waiting_bytes()
        };
        peers.map(bytes).sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn ids(&self) -> Vec<PeerId> {
        self.0.keys().copied().collect()
    }

    pub(crate) fn all_live(&self) -> impl Iterator<Item = (PeerId, &Peer, &Live)> {
        let peers = self.0.iter();
        peers.filter_map(|(id, peer)| Some((*id, peer, peer.live()?)))
    }

    pub(crate) fn all_live_mut(&mut self) -> impl Iterator<Item = (PeerId, &mut Live)> {
        let peers = self.0.iter_mut();
        peers.filter_map(|(id, peer)| Some((*id, peer.live_mut()?)))
    }

    /// Those whose document is stored completely up to `stored`.
    pub(crate) fn waiting(&self) -> Vec<(PeerId, LogSeq)> {
        let waiting = self.0.iter().filter_map(|(id, peer)| match &peer.stage {
            Stage::Waiting(waiting) => Some((*id, waiting.head)),
            Stage::Reserved { .. } | Stage::Live(_) => None,
        });
        waiting.collect()
    }
}
