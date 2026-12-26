//! Everything else that happens, and how it ends.

use std::collections::BTreeSet;
use std::time::Duration;

use zettel_api::{AccessLevel, BodyPoint};
use zettel_collab::frames::ClientFrame;
use zettel_collab::{EditRefused, EditTicket, Entering, Have, Input, OriginalUpdate, Plan, Room};
use zettel_doc::engine::{DocEngine, Edit, Element, MessageLimits, NodePath, TextRun};

use super::browser::{Browser, Link};
use super::steps::Commit;
use super::world::{Checked, MALLORY, World};
use crate::support::{account, client, lines};

impl World {
    pub(crate) fn api(&mut self, at: usize, is_possible: bool) -> Checked {
        if !self.open() {
            return Ok(());
        }
        let word = self.oracle.word();
        // Until it is answered, nothing is promised.
        self.oracle.given_up.insert(word.clone());
        let ticket = EditTicket(self.next_peer * 1_000 + self.api.len() as u64);
        self.next_peer += 1;
        self.api.insert(ticket, word.clone());
        let plan = Plan::new(move |tree, _| {
            let insert = |index, text: &str| Edit::Insert {
                parent: NodePath::ROOT,
                index,
                nodes: vec![
                    Element::new("textBlock")
                        .with_child(TextRun::new(text))
                        .into(),
                ],
            };
            let index = at.min(tree.children.len());
            let last = if is_possible { index } else { 1_000 };
            Ok(vec![insert(index, &word), insert(last, "-")])
        });
        let author = account(9);
        self.input(Input::Edit {
            plan,
            author,
            ticket,
        })
    }

    pub(super) fn answered(
        &mut self,
        ticket: EditTicket,
        result: Result<BodyPoint, EditRefused>,
    ) -> Checked {
        let Some(word) = self.api.remove(&ticket) else {
            return Err("an edit was answered twice".to_owned());
        };
        if let Ok(point) = result {
            if !self.db.has_point(point) {
                return Err("an edit was answered before it was stored".to_owned());
            }
            self.oracle.given_up.remove(&word);
            self.oracle.saved.insert(word);
            return self.oracle.check_saved(&self.stored_text());
        }
        Ok(())
    }

    pub(crate) fn set_level(&mut self, who: usize, level: AccessLevel) -> Checked {
        let who = self.browsers[who].who;
        self.levels.insert(who, level);
        let theirs = self.browsers.iter().filter(|browser| browser.who == who);
        let peers: Vec<_> = theirs.filter_map(Browser::peer).collect();
        for peer in peers {
            self.input(Input::Level { peer, level })?;
        }
        Ok(())
    }

    pub(crate) fn allow_everybody(&mut self) -> Checked {
        for who in 0..self.browsers.len() {
            self.set_level(who, AccessLevel::Edit)?;
        }
        Ok(())
    }

    pub(crate) fn up(&mut self, who: usize) -> Checked {
        let Some(peer) = self.browsers[who].peer() else {
            return Ok(());
        };
        let Some(frame) = self.browsers[who].up.pop_front() else {
            return Ok(());
        };
        let claims = matches!(
            ClientFrame::decode(&frame, &MessageLimits::default()),
            Ok(ClientFrame::Rescue(_))
        );
        if claims {
            self.count("claims");
        }
        self.input(Input::Frame { peer, frame })
    }

    pub(crate) fn down(&mut self, who: usize) -> Checked {
        let Some(down) = self.browsers[who].down.pop_front() else {
            return Ok(());
        };
        let fresh = self.fresh_client();
        let was_joining = matches!(self.browsers[who].link, Link::Joining(_));
        let before = self.browsers[who].peer();
        let effects = self.browsers[who].receive(down, fresh, &self.oracle.deleted)?;
        self.oracle.note(&effects);
        if effects.was_restored {
            self.count("told of a restored page");
        }
        for (what, words) in [
            ("offered", &effects.offered),
            ("confirmed", &effects.confirmed),
        ] {
            words.iter().for_each(|_| self.count(what));
        }
        let browser = &self.browsers[who];
        if browser.peer().is_none() {
            self.broken.extend(before);
        }
        if was_joining && matches!(browser.link, Link::Live(_)) {
            self.check_nothing_forgotten(who)?;
        }
        Ok(())
    }

    /// From `ready` on, a browser shows nothing that the server lacks without knowing it.
    pub(super) fn check_nothing_forgotten(&self, who: usize) -> Checked {
        let browser = &self.browsers[who];
        let unsaved: BTreeSet<_> = browser.unsaved_words().collect();
        let stored = self.stored_text();
        let shown = browser.editor.text();
        let mut settled = self
            .oracle
            .typed
            .iter()
            .filter(|word| !unsaved.contains(word));
        let forgotten = settled.find(|word| {
            shown.contains(word.as_str())
                && !stored.contains(word.as_str())
                && !self.oracle.deleted.contains(*word)
        });
        forgotten.map_or(Ok(()), |word| {
            Err(format!("{word} is gone and nobody was told"))
        })
    }

    /// Loads the page again. If something is unsaved, the browser asks, and this person insists.
    pub(crate) fn reload(&mut self, who: usize) {
        self.disconnect(who);
        let client = self.fresh_client();
        let old = &self.browsers[who];
        let abandoned: Vec<_> = old.unsaved_words().cloned().collect();
        self.oracle.given_up.extend(abandoned);
        self.browsers[who] = Browser::new(old.who, client);
    }

    /// A page that has died sends what was on its way, and nothing more.
    fn bury(&mut self, who: usize) -> Checked {
        if self.browsers[who].is_dead {
            self.count("died after a claim");
            while !self.browsers[who].up.is_empty() {
                self.up(who)?;
            }
            self.reload(who);
        }
        Ok(())
    }

    pub(crate) fn disconnect(&mut self, who: usize) {
        self.broken.extend(self.browsers[who].peer());
        self.browsers[who].disconnect();
    }

    pub(crate) fn everybody_leaves(&mut self) -> Checked {
        (0..self.browsers.len()).for_each(|who| self.disconnect(who));
        while !self.broken.is_empty() {
            self.notice()?;
        }
        Ok(())
    }

    pub(crate) fn sync(&mut self, who: usize) -> Checked {
        self.browsers[who].flush();
        self.bury(who)?;
        while !self.browsers[who].up.is_empty() {
            self.up(who)?;
        }
        self.save()?;
        while !self.browsers[who].down.is_empty() {
            self.down(who)?;
        }
        Ok(())
    }

    pub(crate) fn notice(&mut self) -> Checked {
        let peer = self.broken.pop_front();
        peer.map_or(Ok(()), |peer| {
            self.joining.remove(&peer);
            self.input(Input::Leave(peer))
        })
    }

    pub(crate) fn wait(&mut self, time: Duration) -> Checked {
        let end = self.now + time;
        for _ in 0..1_000 {
            let deadline = self.room.as_ref().and_then(Room::next_deadline);
            let Some(deadline) = deadline.filter(|deadline| *deadline <= end) else {
                self.now = end;
                return Ok(());
            };
            self.now = self.now.max(deadline);
            self.input(Input::Deadline)?;
        }
        Err("the room wakes up all the time".to_owned())
    }

    /// The process is gone, at whatever point it was. A commit that had not ended never does: the next
    /// server takes the epoch first.
    pub(crate) fn crash(&mut self) {
        self.count("crashes");
        self.lives += 1;
        self.db.take_over(self.lives);
        self.leave_room();
        self.browsers.iter_mut().for_each(Browser::disconnect);
    }

    pub(crate) fn set_down(&mut self, is_down: bool) {
        self.is_down = is_down;
    }

    pub(crate) fn compact(&mut self) {
        if !self.is_down {
            self.db.compact();
        }
    }

    pub(crate) fn clean(&mut self) {
        if !self.is_down {
            self.db.clean();
        }
    }

    pub(crate) fn back_up(&mut self) {
        self.backup = Some(self.db.clone());
    }

    /// Somebody puts an earlier state back, and starts the server again.
    pub(crate) fn restore(&mut self) {
        let Some(backup) = self.backup.clone() else {
            return;
        };
        self.db = backup;
        self.crash();
        let browsers = self.browsers.iter();
        let unsaved = browsers.flat_map(Browser::unsaved_words).cloned().collect();
        self.oracle.restored(&self.stored_text(), &unsaved);
    }

    /// A socket of an attacker, who has the right to edit. It has gone right after its frame.
    pub(crate) fn attack(&mut self, id: u64, update: Vec<u8>) -> Checked {
        if !self.open() || self.is_down {
            return Ok(());
        }
        let peer = self.fresh_peer();
        self.reserve_as(peer, client(id), MALLORY)?;
        let have = Have::Through(self.db.point(self.db.last()));
        let level = AccessLevel::Edit;
        self.input(Input::Enter(Entering { peer, level, have }))?;
        let update = OriginalUpdate::new(update.into());
        let frame = ClientFrame::Update(update).encode();
        self.input(Input::Frame { peer, frame })?;
        self.broken.push_back(peer);
        Ok(())
    }

    pub(super) fn is_quiet(&self) -> bool {
        let is_settled = |browser: &Browser| {
            matches!(browser.link, Link::Live(_))
                && browser.unsettled.is_empty()
                && browser.up.is_empty()
                && browser.down.is_empty()
        };
        let room = self.room.as_ref();
        self.browsers.iter().all(is_settled)
            && self.work.is_empty()
            && self.broken.is_empty()
            && self.db.notes.is_empty()
            && room.is_some_and(|room| room.slot().is_empty() && !room.is_waiting())
    }

    /// Everything works again, and everybody stays until nothing is left to do.
    pub(crate) fn finish(&mut self) -> Checked {
        self.set_down(false);
        self.allow_everybody()?;
        for _ in 0..200 {
            for who in 0..self.browsers.len() {
                self.join(who)?;
                self.sync(who)?;
            }
            self.commit(Commit::LostUnheard)?;
            self.hear()?;
            self.save()?;
            while self.work()? {}
            self.notice()?;
            if self.is_quiet() {
                return self.check_end();
            }
            self.wait(Duration::from_secs(1))?;
        }
        Err("it never comes to rest".to_owned())
    }

    pub(super) fn check_end(&self) -> Checked {
        let tree = self.db.document().tree().unwrap();
        let stored = lines(&tree).join("\n");
        for browser in &self.browsers {
            let shown = browser.editor.text();
            if shown != stored {
                return Err(format!("shown {shown:?}, stored {stored:?}"));
            }
        }
        self.oracle.check_all(&stored)
    }
}
