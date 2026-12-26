//! Everything else that happens, and how it ends.

use std::collections::BTreeSet;
use std::time::Duration;

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint, EditRefusal, PageServerMessage};
use zettel_collab::frames::{ClientFrame, ServerFrame};
use zettel_collab::{
    CloseReason, EditRefused, EditTicket, Entering, Have, Input, OriginalUpdate, PeerId, Plan, Room,
};
use zettel_doc::engine::{DocEngine, Edit, Element, MessageLimits, NodePath, TextRun};

use super::attacks;
use super::browser::{Browser, Down, Link};
use super::programs::Asked;
use super::steps::Commit;
use super::world::{Checked, MALLORY, World};
use crate::support::editor::Editor;
use crate::support::{account, client, lines};

impl World {
    pub(crate) fn api(&mut self, at: usize, is_possible: bool) -> Checked {
        if !self.open() {
            return Ok(());
        }
        let word = self.oracle.word();
        let ticket = self.ticket(Asked::writes(word.clone()));
        let plan = Plan::new(0, move |tree, _| {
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
        if ticket.0 > attacks::FIRST_TICKET {
            return Ok(());
        }
        let Some(asked) = self.api.remove(&ticket) else {
            return Err("an edit was answered twice".to_owned());
        };
        match result {
            Ok(point) if !self.db.has_point(point) => {
                Err("an edit was answered before it was stored".to_owned())
            }
            Ok(_) => {
                self.oracle.given_up.remove(&asked.word);
                self.oracle.taken(asked.removes, true);
                self.oracle.saved.insert(asked.word);
                self.oracle.check_saved(&self.stored_text())
            }
            Err(_) => {
                self.oracle.taken(asked.removes, false);
                Ok(())
            }
        }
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
        if !self.can_send(who) {
            return Ok(());
        }
        let Some(frame) = self.browsers[who].up.pop_front() else {
            return Ok(());
        };
        match ClientFrame::decode(&frame, &MessageLimits::default()) {
            Ok(ClientFrame::Rescue(_)) => self.count("claims"),
            Ok(ClientFrame::Update(_)) => return self.update_arrives(who, peer, frame),
            Ok(ClientFrame::Join(_) | ClientFrame::Awareness(_)) | Err(_) => {}
        }
        self.input(Input::Frame { peer, frame })
    }

    /// Whether the server reads from this browser, which has something to send.
    pub(super) fn can_send(&self, who: usize) -> bool {
        let browser = &self.browsers[who];
        !browser.up.is_empty() && !self.not_read.contains(&account(browser.who))
    }

    fn update_arrives(&mut self, who: usize, peer: PeerId, frame: Bytes) -> Checked {
        let (number, words) = self.browsers[who].arrives();
        self.input(Input::Frame { peer, frame })?;
        let is_no = |down: &Down| match down {
            Down::Close(_) => true,
            Down::Frame(frame) => match ServerFrame::decode(frame) {
                Ok(ServerFrame::Message(PageServerMessage::Refused { first, .. })) => {
                    first <= number
                }
                Ok(_) | Err(_) => false,
            },
        };
        let is_waiting = self.room.as_ref().is_none_or(Room::is_waiting);
        let browser = &self.browsers[who];
        // Nothing is taken after a refusal, whether the browser has heard of that yet or not.
        let is_refused = browser.is_refused || browser.down.iter().any(is_no);
        if !is_waiting && !is_refused {
            self.in_room.extend(words);
        }
        Ok(())
    }

    /// A room that was passed cannot know whose a client id is, nor what somebody has read whom it did not send
    /// it. Until it notices, it may turn away an honest browser, which then offers what is not saved.
    fn excused(&self, down: Down) -> Option<Down> {
        if !self.was_passed {
            return Some(down);
        }
        match down {
            Down::Close(CloseReason::ClientIdTaken | CloseReason::Invalid) => {
                Some(Down::Close(CloseReason::StartedOver))
            }
            Down::Frame(frame) => {
                let is_refused = matches!(
                    ServerFrame::decode(&frame),
                    Ok(ServerFrame::Message(PageServerMessage::Refused {
                        reason: EditRefusal::Invalid,
                        ..
                    }))
                );
                (!is_refused).then_some(Down::Frame(frame))
            }
            Down::Close(_) => Some(down),
        }
    }

    pub(crate) fn down(&mut self, who: usize) -> Checked {
        let Some(down) = self.browsers[who].down.pop_front() else {
            return Ok(());
        };
        let Some(down) = self.excused(down) else {
            return Ok(());
        };
        let fresh = self.fresh_client();
        let was_joining = matches!(self.browsers[who].link, Link::Joining(_));
        let before = self.browsers[who].peer();
        let effects = self.browsers[who].receive(down, fresh)?;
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
                && !self.oracle.is_taken_away(word)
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
        // What the server has taken is not lost with the page.
        let text = self.stored_text();
        let is_there =
            |word: &&String| self.in_room.contains(*word) || text.contains(word.as_str());
        let abandoned = old.unsaved_words().filter(|word| !is_there(word));
        let abandoned: Vec<_> = abandoned.cloned().collect();
        self.oracle.given_up.extend(abandoned);
        self.browsers[who] = Browser::new(old.who, client);
    }

    /// A page that has died sends what was on its way, and nothing more.
    fn bury(&mut self, who: usize) -> Checked {
        if self.browsers[who].is_dead {
            self.count("died after a claim");
            while self.can_send(who) {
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
        while self.can_send(who) {
            self.up(who)?;
        }
        self.save()?;
        while !self.browsers[who].down.is_empty() {
            self.down(who)?;
        }
        Ok(())
    }

    /// Everybody has heard and answered everything, and then a commit takes this long.
    pub(crate) fn slow_save(&mut self, time: Duration) -> Checked {
        for _ in 0..3 {
            for who in 0..self.browsers.len() {
                while !self.browsers[who].down.is_empty() {
                    self.down(who)?;
                }
                self.browsers[who].flush();
                self.bury(who)?;
                while self.can_send(who) {
                    self.up(who)?;
                }
            }
        }
        self.take();
        self.wait(time)?;
        self.commit(Commit::Stored)?;
        self.hear()
    }

    /// Somebody sends as fast as they can, and goes. A little more arrives after the server has stopped
    /// reading.
    pub(crate) fn flood(&mut self, updates: usize) -> Checked {
        if !self.open() || self.is_down {
            return Ok(());
        }
        let id = self.fresh_client();
        let mut editor = Editor::new(id);
        editor.receive(&self.db.document().diff(&[0]).unwrap());
        let peer = self.enter_as_mallory(id)?;
        let mut more = 10;
        let mut update = editor.add_block(0, "f", "f");
        for _ in 0..updates {
            if self.not_read.contains(&account(MALLORY)) {
                more -= 1;
            }
            if more == 0 {
                break;
            }
            let next = editor.type_in(0, true, "f");
            let frame = OriginalUpdate::new(std::mem::replace(&mut update, next).into());
            let frame = ClientFrame::Update(frame).encode();
            self.input(Input::Frame { peer, frame })?;
        }
        self.broken.push_back(peer);
        Ok(())
    }

    /// A socket of the attacker, who has the right to edit.
    fn enter_as_mallory(&mut self, id: u64) -> Result<PeerId, String> {
        let peer = self.fresh_peer();
        self.reserve_as(peer, client(id), MALLORY)?;
        let have = Have::Through(self.db.point(self.db.last()));
        let level = AccessLevel::Edit;
        self.input(Input::Enter(Entering { peer, level, have }))?;
        Ok(peer)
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

    /// Everybody joins, and the server does what the room asks for meanwhile. After some tries whoever is not
    /// there yet stays away.
    pub(crate) fn everybody_comes(&mut self) -> Checked {
        for _ in 0..10 {
            for who in 0..self.browsers.len() {
                self.join(who)?;
                while !self.browsers[who].down.is_empty() {
                    self.down(who)?;
                }
            }
            while self.work()? {}
        }
        Ok(())
    }

    /// The same server opens the page again before the last commit of the room has ended.
    pub(crate) fn room_dies(&mut self) -> Checked {
        for who in 0..self.browsers.len() {
            self.browsers[who].flush();
            self.bury(who)?;
            while self.can_send(who) {
                self.up(who)?;
            }
        }
        self.take();
        let saving = self.saving.take().filter(|saving| saving.ended.is_none());
        let batch = saving.map(|saving| saving.batch);
        // Only that says what becomes of them.
        let asked = batch.as_ref().map(|_| std::mem::take(&mut self.api));
        self.leave_room();
        if let Some(asked) = asked {
            self.count("died in a save");
            self.asked_of_the_dead = asked.into_values().collect();
        }
        self.of_the_dead = batch;
        self.browsers.iter_mut().for_each(Browser::disconnect);
        Ok(())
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
        self.attack_with(id, ClientFrame::Update(OriginalUpdate::new(update.into())))
    }

    /// Several sockets that want the page.
    pub(crate) fn crowd(&mut self, sockets: usize) -> Checked {
        for _ in 0..sockets {
            if self.open() && !self.is_down {
                let id = self.fresh_client();
                let peer = self.enter_as_mallory(id)?;
                self.broken.push_back(peer);
            }
        }
        Ok(())
    }

    pub(crate) fn attack_with(&mut self, id: u64, frame: ClientFrame) -> Checked {
        if !self.open() || self.is_down {
            return Ok(());
        }
        let peer = self.enter_as_mallory(id)?;
        let frame = frame.encode();
        self.input(Input::Frame { peer, frame })?;
        self.broken.push_back(peer);
        Ok(())
    }

    pub(super) fn is_quiet(&self) -> bool {
        let is_settled = |browser: &Browser| {
            matches!(browser.link, Link::Live(_))
                && !browser.has_unsent()
                && browser.up.is_empty()
                && browser.down.is_empty()
        };
        let room = self.room.as_ref();
        self.browsers.iter().all(is_settled)
            && self.work.is_empty()
            && self.broken.is_empty()
            && (self.db.notes.is_empty() || !self.has_room())
            && room.is_some_and(|room| room.slot().is_empty() && !room.is_waiting())
    }

    /// Whether the page can take what waits to be put back. If not, that stays in the database.
    fn has_room(&self) -> bool {
        let bytes = self.db.document().diff(&[0]).unwrap().len();
        let notes = self
            .db
            .notes
            .values()
            .map(|note| note.text.text.len() + 500);
        bytes + notes.sum::<usize>() < self.document_bytes
    }

    /// Whether the room was passed and has not noticed yet.
    fn is_behind(&self) -> bool {
        let stored = self.room.as_ref().map(|room| room.stored());
        self.was_passed && stored.is_some_and(|stored| stored != self.db.point(self.db.last()))
    }

    /// Everything works again, and everybody stays until nothing is left to do.
    pub(crate) fn finish(&mut self) -> Checked {
        self.set_down(false);
        self.allow_everybody()?;
        self.commit_of_the_dead()?;
        for round in 0..200 {
            for who in 0..self.browsers.len() {
                self.join(who)?;
                self.sync(who)?;
            }
            self.commit(Commit::LostUnheard)?;
            self.hear()?;
            self.save()?;
            while self.work()? {}
            self.notice()?;
            if self.is_quiet() && !self.is_behind() {
                return self.check_end();
            }
            if self.is_behind() && round % 10 == 9 {
                // It finds out when somebody comes who has read more than it knows, and that takes a few rounds.
                self.everybody_leaves()?;
            }
            self.wait(Duration::from_secs(1))?;
        }
        let browsers = self.browsers.iter().map(|browser| {
            let (up, down) = (browser.up.len(), browser.down.len());
            let (link, unsent) = (browser.link, browser.has_unsent());
            format!(
                "{link:?}, unsent {unsent}, refused {}, up {up}, down {down}",
                browser.is_refused
            )
        });
        let browsers: Vec<_> = browsers.collect();
        let (notes, work, broken) = (self.db.notes.len(), &self.work, &self.broken);
        let bytes = self.db.document().diff(&[0]).unwrap().len();
        Err(format!(
            "it never comes to rest: {browsers:#?}, notes {notes}, work {work:?}, broken {broken:?}, \
             {bytes} bytes, not read {:?}",
            self.not_read
        ))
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
        self.oracle.check_all(&self.stored_text())
    }
}
