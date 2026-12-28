//! The saver, and the work that the room asks for.

use bytes::Bytes;
use zettel_api::BodyPoint;
use zettel_collab::{
    Batch, Input, Room, SaveResult, SettleNews, SettleWish, SnapshotNews, StartOverResult,
    fresh_document,
};
use zettel_doc::engine::{ClientId, DocEngine, OctoEngine};

use super::programs::commenter;
use super::steps::Commit;
use super::world::{Checked, Saving, Work, World};
use crate::support::db::Db;
use crate::support::editor::Editor;
use crate::support::{client as client_of, config};

/// What the server does by itself deletes nothing that anybody has written, whatever it is for.
fn check_the_server(db: &Db, batch: &Batch) -> Checked {
    if batch.rows().any(|row| row.author == Some(commenter())) {
        return Err("the mark of a comment is stored as an edit of who commented".to_owned());
    }
    if batch.rows().all(|row| row.author.is_some()) {
        return Ok(());
    }
    let mut page = Editor::new(1);
    page.receive(&db.document().diff(&[0]).unwrap());
    let mut before = page.letters();
    for row in batch.rows() {
        page.receive(row.update.as_bytes());
        let after = page.letters();
        for (client, letters) in &before {
            let is_somebody = db.owners.contains_key(&client_of(*client));
            let left = after.get(client).copied().unwrap_or(0);
            if row.author.is_none() && is_somebody && left < *letters {
                return Err(format!("the server has deleted letters of {client}"));
            }
        }
        before = after;
    }
    Ok(())
}

impl World {
    pub(crate) fn take(&mut self) {
        let slot = self.room.as_ref().map(Room::slot);
        if let (None, Some(batch)) = (&self.saving, slot.and_then(|slot| slot.freeze(self.now))) {
            self.saving = Some(Saving { batch, ended: None });
        }
    }

    /// The saver forgets the batch it has.
    pub(crate) fn lose_batch(&mut self, late: bool) {
        if let Some(saving) = self.saving.take() {
            self.count("lost batches");
            self.late = late.then_some(saving.batch);
        }
    }

    /// The commit of a lost batch comes after all. Whatever was saved meanwhile stays as it is.
    pub(crate) fn commit_late(&mut self) -> Checked {
        let Some(batch) = self.late.take().filter(|_| !self.is_down) else {
            return Ok(());
        };
        self.count("late commits");
        self.db.save(&batch, self.db.epoch);
        self.oracle.check_saved(&self.stored_text())
    }

    pub(crate) fn commit_of_the_dead(&mut self) -> Checked {
        let batch = self.of_the_dead.take().filter(|_| !self.is_down);
        let saved = batch.map(|batch| self.db.save(&batch, self.db.epoch));
        if saved == Some(SaveResult::Saved) && self.room.is_some() {
            self.count("stored past a room");
            self.was_passed = true;
        }
        self.forget_programs_of_the_dead();
        self.oracle.check_saved(&self.stored_text())
    }

    pub(crate) fn commit(&mut self, commit: Commit) -> Checked {
        let Some(saving) = self.saving.as_mut().filter(|saving| saving.ended.is_none()) else {
            return Ok(());
        };
        let commit = if self.is_down { Commit::Failed } else { commit };
        check_the_server(&self.db, &saving.batch)?;
        saving.ended = Some(match commit {
            Commit::Stored => self.db.save(&saving.batch, self.db.epoch),
            Commit::StoredUnheard => {
                self.db.save(&saving.batch, self.db.epoch);
                SaveResult::Unclear
            }
            Commit::LostUnheard => SaveResult::Unclear,
            Commit::Failed => SaveResult::Failed,
            Commit::Locked => SaveResult::Locked,
        });
        let is_stored = saving.ended == Some(SaveResult::Saved);
        self.count(if is_stored {
            "saves"
        } else {
            "saves that failed"
        });
        if self.saving.as_ref().and_then(|saving| saving.ended) == Some(SaveResult::Conflict) {
            if !self.was_passed {
                return Err("two entries with one number".to_owned());
            }
            self.count("conflicts");
        }
        self.oracle.check_saved(&self.stored_text())
    }

    pub(crate) fn hear(&mut self) -> Checked {
        let Some(result) = self.saving.as_ref().and_then(|saving| saving.ended) else {
            return Ok(());
        };
        let saving = self.saving.take();
        saving.map_or(Ok(()), |saving| {
            self.input(Input::Saved(saving.batch.ended(result)))
        })
    }

    pub(crate) fn save(&mut self) -> Checked {
        self.take();
        self.commit(Commit::Stored)?;
        self.hear()
    }

    /// Does the next piece of work. `false` if there is none, or if the database is away.
    pub(crate) fn work(&mut self) -> Result<bool, String> {
        if self.is_down {
            return Ok(false);
        }
        let Some(work) = self.work.pop_front() else {
            return Ok(false);
        };
        match work {
            Work::Reload => {
                let (body, client) = (self.db.open_body(), ClientId::random());
                self.input(Input::Reloaded { body, client })?;
            }
            Work::Settle(wish) => self.settle(wish)?,
            Work::StartOver(from) => self.start_over(from)?,
        }
        Ok(true)
    }

    pub(super) fn settle(&mut self, wish: SettleWish) -> Checked {
        let news = if wish.snapshot {
            self.db.compact();
            let bytes = self.db.snapshot.as_ref().map_or(0, Bytes::len);
            SnapshotNews::Stored { bytes }
        } else {
            SnapshotNews::None
        };
        self.db.projected = wish.through.get();
        if wish.revision {
            self.db.revised = Some(wish.through.get());
        }
        let ours = self
            .room
            .as_ref()
            .and_then(|room| room.state_vector_at(self.db.point(self.db.last())));
        let stored = self.db.document().state_vector().unwrap();
        if ours.is_some_and(|ours| ours.as_bytes() != stored) {
            return Err("the room's document is not what is stored".to_owned());
        }
        self.input(Input::Settled(wish, SettleNews::Done(news)))
    }

    pub(super) fn start_over(&mut self, from: BodyPoint) -> Checked {
        let has_moved_on = self.was_passed && self.db.point(self.db.last()) != from;
        if has_moved_on || !self.db.notes.is_empty() {
            return self.input(Input::StartedOver(StartOverResult::NotNow));
        }
        self.forget_the_room();
        let tree = self.db.document().tree().unwrap();
        let fresh = fresh_document::<OctoEngine>(&tree, ClientId::random(), config());
        let is_done = self
            .db
            .start_over(from, fresh.map_err(|error| error.to_string())?);
        if !is_done {
            return Err("an entry was stored while the page started over".to_owned());
        }
        self.oracle.check_saved(&self.stored_text())?;
        self.input(Input::StartedOver(StartOverResult::Done))
    }
}
