//! The server's side of a socket, as its task does it, and the network.

use zettel_api::{BodyPoint, UserId};
use zettel_collab::frames::{LogFrame, ServerFrame};
use zettel_collab::{
    CatchUp, CloseReason, Entering, Have, History, Input, PeerId, Position, Reserve, StateVector,
    StoredUpdate,
};
use zettel_doc::engine::ClientId;

use super::browser::{Down, Link};
use super::world::{Checked, Joining, LOG_PAGE, World};
use crate::support::{client, person};

impl World {
    /// A browser connects, or its join gets one step further.
    pub(crate) fn join(&mut self, who: usize) -> Checked {
        match self.browsers[who].link {
            Link::Down => self.reserve(who),
            Link::Joining(peer) => self.go_on(who, peer),
            Link::Live(_) => Ok(()),
        }
    }

    pub(super) fn reserve(&mut self, who: usize) -> Checked {
        if !self.open() {
            return Ok(());
        }
        let peer = self.fresh_peer();
        let browser = &mut self.browsers[who];
        browser.flush();
        browser.link = Link::Joining(peer);
        let (id, account) = (client(browser.client), browser.who);
        self.joining.insert(peer, Joining::Reserved);
        self.checked.insert(peer, self.level_of(account));
        self.reserve_as(peer, id, account)
    }

    pub(crate) fn reserve_as(&mut self, peer: PeerId, id: ClientId, who: u128) -> Checked {
        let stored_owner: Option<UserId> = self.db.owners.get(&id).copied();
        self.input(Input::Reserve(Reserve {
            peer,
            client: id,
            person: person(who),
            stored_owner,
        }))
    }

    pub(super) fn go_on(&mut self, who: usize, peer: PeerId) -> Checked {
        if self.is_down {
            return Ok(());
        }
        match self.joining.get(&peer) {
            Some(Joining::Reserved) => self.start_catch_up(who, peer),
            // One page after the other, and in between everything else goes on.
            Some(Joining::Reading(at)) if Position::from(*at).seq.get() < self.db.last() => {
                self.read_log(peer)
            }
            Some(Joining::Reading(at)) => {
                let have = Have::Through(*at);
                self.joining.remove(&peer);
                self.enter(who, peer, have)
            }
            None => Ok(()),
        }
    }

    pub(super) fn start_catch_up(&mut self, who: usize, peer: PeerId) -> Checked {
        let point = self.browsers[who].point;
        let any = point.unwrap_or_else(|| self.db.point(self.db.last()));
        match self.db.view(any).catch_up(point) {
            CatchUp::After(_) => {
                self.joining.insert(peer, Joining::Reading(any));
                self.read_log(peer)
            }
            CatchUp::Document(history) => {
                self.count(match history {
                    History::NothingToSay => "documents",
                    History::Restored => "documents, restored",
                    History::NotKnown => "documents, not known",
                });
                self.enter_with_document(who, peer, history)
            }
            CatchUp::OtherGeneration => {
                self.push(peer, Down::Close(CloseReason::StartedOver));
                self.joining.remove(&peer);
                self.input(Input::Leave(peer))
            }
        }
    }

    pub(super) fn enter_with_document(
        &mut self,
        who: usize,
        peer: PeerId,
        history: History,
    ) -> Checked {
        self.joining.remove(&peer);
        let state_vector = StateVector::new(self.browsers[who].editor.state_vector().into());
        let have = Have::Document {
            state_vector,
            history,
        };
        self.enter(who, peer, have)
    }

    /// Enters with what the check has found, and says so if that is not true any more.
    fn enter(&mut self, who: usize, peer: PeerId, have: Have) -> Checked {
        let now = self.level_of(self.browsers[who].who);
        let level = self.checked.get(&peer).copied().unwrap_or(now);
        self.input(Input::Enter(Entering { peer, level, have }))?;
        if level == now {
            return Ok(());
        }
        self.checked.insert(peer, now);
        self.input(Input::Level { peer, level: now })
    }

    /// Sends a page of the log straight from the table.
    pub(super) fn read_log(&mut self, peer: PeerId) -> Checked {
        let mut browsers = self.browsers.iter();
        let Some(who) = browsers.position(|browser| browser.peer() == Some(peer)) else {
            return Ok(());
        };
        let at = match self.joining.get(&peer) {
            Some(Joining::Reading(at)) => *at,
            Some(Joining::Reserved) | None => self.sent_through(who),
        };
        let from = Position::from(at).seq.get() + 1;
        if from <= self.db.last() && !self.db.rows.contains_key(&from) {
            // It was cleaned away in the meantime.
            return self.enter_with_document(who, peer, History::NotKnown);
        }
        let rows: Vec<_> = self.db.rows.range(from..).take(LOG_PAGE).collect();
        let entries = rows
            .iter()
            .map(|(_, row)| StoredUpdate::from_log(row.data.clone()));
        let entries: Vec<_> = entries.collect();
        let through = rows.last().map_or(at, |(seq, _)| self.db.point(**seq));
        self.joining.insert(peer, Joining::Reading(through));
        if entries.is_empty() {
            return Ok(());
        }
        let received = 0;
        let frame = ServerFrame::Log(LogFrame {
            through,
            received,
            entries,
        });
        self.send(&[peer], &frame.encode())
    }

    /// Up to where a socket has been sent the log, counting what is still on its way.
    pub(super) fn sent_through(&self, who: usize) -> BodyPoint {
        let browser = &self.browsers[who];
        let on_its_way = browser.down.iter().rev().find_map(|down| match down {
            Down::Frame(frame) => match ServerFrame::decode(frame) {
                Ok(ServerFrame::Log(log)) => Some(log.through),
                Ok(_) | Err(_) => None,
            },
            Down::Close(_) => None,
        });
        on_its_way
            .or(browser.point)
            .expect("it entered with a point")
    }
}
