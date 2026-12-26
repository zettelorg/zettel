//! The engine on top of `y-octo`. Nothing outside this directory names that crate.

mod convert;
mod range;
mod read;
mod write;

use std::any::Any as Payload;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use y_octo::{
    Doc, DocOptions, JwstCodecResult, ReadLimits, StateVector, Subscription, Update, XMLFragment,
    merge_updates_v1,
};

use super::error::{
    ApplyError, DiffError, EditError, EditRefusal, Fault, LoadError, Refusal, SnapshotError,
};
use super::held::{Held, HeldUpdates};
use super::size::SizeBudget;
use super::snapshot::{Snapshot, Stored};
use super::update::{ROOT, UpdateScan, scan};
use super::{Applied, ClientId, Config, DocEngine, Edit, Tree};

/// Steps of work for each allowed struct when an update is put in place, y-octo's own ratio. It
/// ends crafted updates in which every struct conflicts with every other.
const STEPS_PER_STRUCT: usize = 32;

/// Nesting inside one attribute value, the same as the scan allows.
const MAX_VALUE_DEPTH: usize = 32;

impl ClientId {
    /// An id nobody else has: 53 random bits.
    #[must_use]
    pub fn random() -> Self {
        // y-octo draws from the ids JavaScript can hold, so there always is one.
        Self::new(y_octo::random_client_id()).unwrap_or_else(Self::random)
    }
}

/// What the document reported after a change.
#[derive(Debug)]
struct Commit {
    /// Made by this engine, not by a peer's update.
    is_own: bool,
    update: Vec<u8>,
}

/// A [`DocEngine`] built on `y-octo`.
#[derive(Debug)]
pub struct OctoEngine {
    doc: Doc,
    root: XMLFragment,
    config: Config,
    commits: Arc<Mutex<Vec<Commit>>>,
    /// Fills `commits` for as long as it lives.
    subscription: Option<Subscription>,
    size: SizeBudget,
    held: HeldUpdates,
    is_broken: bool,
}

/// Runs a call into y-octo and catches a panic, which must not take other pages down. After some
/// crafted updates it does panic, in builds with debug assertions.
fn contained<T>(call: impl FnOnce() -> T) -> Result<T, Fault> {
    // The document is given up after a panic, so nobody sees what it left half done.
    catch_unwind(AssertUnwindSafe(call)).map_err(|payload| Fault::Panicked(message(&*payload)))
}

fn message(payload: &(dyn Payload + Send)) -> String {
    let text = payload.downcast_ref::<&str>().copied();
    let text = text.or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    text.unwrap_or("no message").to_owned()
}

/// The same for calls that can fail, where any failure is a fault.
fn sound<T>(call: impl FnOnce() -> JwstCodecResult<T>) -> Result<T, Fault> {
    contained(call)?.map_err(|error| Fault::Failed(error.to_string()))
}

fn read_limits(bytes: usize, structs: usize) -> ReadLimits {
    ReadLimits {
        max_input_bytes: bytes,
        max_structs: structs,
        max_any_depth: MAX_VALUE_DEPTH,
        max_content_bytes: bytes,
        ..ReadLimits::default()
    }
}

impl DocEngine for OctoEngine {
    fn load(client: ClientId, stored: &Stored<'_>, config: Config) -> Result<Self, LoadError> {
        let mut engine = Self::empty(client, config)?;
        engine.load_stored(stored)?;
        engine.subscribe();
        engine.check_nesting()?;
        engine.count_held(&stored.log)?;
        Ok(engine)
    }

    fn apply_update(&mut self, update: &[u8]) -> Result<Applied, ApplyError> {
        self.check_usable()?;
        let found = self.inspect(update)?;
        if found.is_empty() {
            return Ok(Applied::Unchanged);
        }
        let limits = &self.config.limits;
        let limits = read_limits(limits.update_bytes, limits.update_structs);
        let decoded = contained(|| Update::decode_v1_with_limits(update, &limits))?
            .map_err(|error| Refusal::Undecodable(error.to_string()))?;

        let applied = self.apply_decoded(decoded, update.len(), &found);
        self.is_broken = applied.is_err();
        Ok(applied?)
    }

    fn held(&self) -> Held {
        self.held.total()
    }

    fn held_log_entries(&self) -> Vec<usize> {
        self.held.log_entries()
    }

    fn state_vector(&self) -> Result<Vec<u8>, Fault> {
        self.check_usable()?;
        sound(|| self.doc.get_state_vector().encode_v1())
    }

    fn diff(&self, state_vector: &[u8]) -> Result<Vec<u8>, DiffError> {
        self.check_usable()?;
        let known = contained(|| StateVector::decode_v1(state_vector))?
            .map_err(|error| DiffError::StateVector(error.to_string()))?;
        Ok(sound(|| self.doc.encode_state_as_update_v1(&known))?)
    }

    fn encode_snapshot(&self) -> Result<Snapshot, SnapshotError> {
        self.check_usable()?;
        if contained(|| self.doc.has_pending_updates())? {
            return Err(SnapshotError::UpdatesHeld(self.held.total().updates));
        }
        let bytes = sound(|| self.doc.encode_update_v1())?;
        Snapshot::prove(self, bytes, &self.config)
    }

    fn tree(&self) -> Result<Tree, Fault> {
        self.check_usable()?;
        sound(|| read::tree(&self.doc, &self.root))
    }

    fn edit(&mut self, edit: &Edit) -> Result<Option<Vec<u8>>, EditError> {
        self.check_usable()?;
        let plan = contained(|| write::plan(&self.doc, &self.root, edit, &self.config))??;
        let weight = plan.weight();
        if weight > 0 && !self.has_room(weight)? {
            let max = self.config.limits.document_bytes;
            return Err(EditRefusal::DocumentTooLarge { max }.into());
        }
        let update = sound(|| plan.carry_out(&self.doc, &self.config.text_holders))
            .and_then(|()| self.take_own_update());
        self.is_broken = update.is_err();
        Ok(update?)
    }
}

impl Drop for OctoEngine {
    /// A document in which y-octo has panicked panics again when it is dropped, which would end
    /// the task that was about to load the page anew.
    fn drop(&mut self) {
        let empty = DocOptions::from_identity(0, String::new()).build();
        let doc = std::mem::replace(&mut self.doc, empty);
        let _ = contained(|| drop(doc));
    }
}

impl OctoEngine {
    fn empty(client: ClientId, config: Config) -> Result<Self, Fault> {
        let doc = DocOptions::from_identity(client.get(), String::new()).build();
        Ok(Self {
            root: sound(|| doc.get_or_create_xml_fragment(ROOT))?,
            doc,
            commits: Arc::default(),
            subscription: None,
            size: SizeBudget::new(config.limits.document_bytes),
            held: HeldUpdates::default(),
            is_broken: false,
            config,
        })
    }

    fn load_stored(&mut self, stored: &Stored<'_>) -> Result<(), LoadError> {
        let limits = &self.config.limits;
        let steps = limits.update_structs.saturating_mul(STEPS_PER_STRUCT);
        let stored_steps = limits.stored_structs.saturating_mul(STEPS_PER_STRUCT);
        let limits = read_limits(limits.stored_bytes, limits.stored_structs);

        self.doc.set_max_remote_integration_steps(stored_steps);
        if let Some(snapshot) = stored.snapshot {
            self.load_piece(snapshot, &limits)
                .map_err(LoadError::Snapshot)?;
            if contained(|| self.doc.has_pending_updates())? {
                return Err(LoadError::SnapshotIncomplete);
            }
        }
        for (index, update) in stored.log.iter().enumerate() {
            self.load_piece(update, &limits)
                .map_err(|reason| LoadError::LogEntry { index, reason })?;
        }
        self.doc.set_max_remote_integration_steps(steps);
        Ok(())
    }

    fn load_piece(&mut self, bytes: &[u8], limits: &ReadLimits) -> Result<(), String> {
        let applied = contained(|| {
            let update =
                Update::decode_v1_with_limits(bytes, limits).map_err(|error| error.to_string())?;
            let applied = self.doc.apply_update(update);
            applied.map_err(|error| error.to_string())
        });
        applied.map_err(|fault| fault.to_string())?
    }

    /// From here on every change is reported. Loading a page is not a change.
    fn subscribe(&mut self) {
        let commits = Arc::clone(&self.commits);
        let subscription = self.doc.subscribe(move |event| {
            let mut commits = commits.lock().unwrap_or_else(PoisonError::into_inner);
            commits.push(Commit {
                is_own: event.local,
                update: event.update.clone(),
            });
        });
        self.subscription = Some(subscription);
    }

    fn check_usable(&self) -> Result<(), Fault> {
        if self.is_broken {
            Err(Fault::Unusable)
        } else {
            Ok(())
        }
    }

    /// Turns away what can be told from the bytes and the state of the document alone.
    fn inspect(&mut self, update: &[u8]) -> Result<UpdateScan, ApplyError> {
        let bytes = update.len();
        let max = self.config.limits.update_bytes;
        if bytes > max {
            return Err(Refusal::UpdateTooLarge { bytes, max }.into());
        }
        let found = scan(update, self.config.limits.update_structs)?;
        let only_deletes = found.structs == 0;
        if !only_deletes && !self.has_room(bytes)? {
            let max = self.config.limits.document_bytes;
            return Err(Refusal::DocumentTooLarge { max }.into());
        }
        let held = self.held.total();
        let no_more_may_wait = held.updates >= self.config.limits.held_updates
            || held.bytes.saturating_add(bytes) > self.config.limits.held_bytes;
        if no_more_may_wait {
            let known = contained(|| self.doc.get_state_vector())?;
            if found.would_wait(|client| known.get(&client)) {
                let Held { updates, bytes } = held;
                return Err(Refusal::TooManyHeld { updates, bytes }.into());
            }
        }
        Ok(found)
    }

    fn apply_decoded(
        &mut self,
        decoded: Update,
        bytes: usize,
        found: &UpdateScan,
    ) -> Result<Applied, Fault> {
        let was_waiting = contained(|| self.doc.has_pending_updates())?;
        sound(|| self.doc.apply_update(decoded))?;
        if found.adds_types || was_waiting {
            self.check_nesting()?;
        }
        let is_held = self.settle_held(found, bytes)?;
        let commits = self.take_commits();
        let is_changed = !commits.is_empty();
        let own = commits.into_iter().filter(|commit| commit.is_own);
        let cleanup = merged(own.map(|commit| commit.update).collect())?;

        let cleanup_bytes = cleanup.as_ref().map_or(0, Vec::len);
        self.size.grow(
            bytes + cleanup_bytes,
            found.structs + found.deleted_ranges + cleanup_bytes,
        );
        self.check_size()?;
        Ok(match (is_held, is_changed) {
            (true, _) => Applied::Held { cleanup },
            (false, true) => Applied::Changed { cleanup },
            (false, false) => Applied::Unchanged,
        })
    }

    fn settle_held(&mut self, found: &UpdateScan, bytes: usize) -> Result<bool, Fault> {
        if !contained(|| self.doc.has_pending_updates())? {
            self.held.clear();
            return Ok(false);
        }
        let known = contained(|| self.doc.get_state_vector())?;
        Ok(self
            .held
            .settle(found, bytes, None, |client| known.get(&client)))
    }

    /// Finds out which entries of a log still wait.
    fn count_held(&mut self, log: &[&[u8]]) -> Result<(), Fault> {
        if !contained(|| self.doc.has_pending_updates())? {
            return Ok(());
        }
        let known = contained(|| self.doc.get_state_vector())?;
        for (index, update) in log.iter().enumerate() {
            let found = scan(update, self.config.limits.stored_structs)
                .map_err(|error| Fault::Failed(error.to_string()))?;
            self.held
                .settle(&found, update.len(), Some(index), |client| {
                    known.get(&client)
                });
        }
        Ok(())
    }

    fn check_nesting(&self) -> Result<(), Fault> {
        let max = self.config.limits.nesting;
        if sound(|| read::nests_deeper_than(&self.doc, &self.root, max))? {
            return Err(Fault::NestedTooDeeply { max });
        }
        Ok(())
    }

    fn has_room(&mut self, bytes: usize) -> Result<bool, Fault> {
        self.size.has_room(bytes, || encoded_len(&self.doc))
    }

    fn check_size(&mut self) -> Result<(), Fault> {
        if self.size.is_bearable(|| encoded_len(&self.doc))? {
            return Ok(());
        }
        let max = self.config.limits.document_bytes;
        Err(Fault::DocumentTooLarge { max })
    }

    fn take_commits(&self) -> Vec<Commit> {
        std::mem::take(&mut *self.commits.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The update of the edit that was just made.
    fn take_own_update(&mut self) -> Result<Option<Vec<u8>>, Fault> {
        let commits = self.take_commits();
        let update = merged(commits.into_iter().map(|commit| commit.update).collect())?;
        if let Some(update) = &update {
            // Also a check that the server never sends what it would refuse from a peer.
            let found = scan(update, self.config.limits.stored_structs)
                .map_err(|error| Fault::Failed(error.to_string()))?;
            self.size
                .grow(update.len(), found.structs + found.deleted_ranges);
            self.check_size()?;
        }
        Ok(update)
    }
}

fn encoded_len(doc: &Doc) -> Result<usize, Fault> {
    Ok(sound(|| doc.encode_update_v1())?.len())
}

/// One update that does what `updates` do. An edit makes two when the engine cleans up after it.
fn merged(mut updates: Vec<Vec<u8>>) -> Result<Option<Vec<u8>>, Fault> {
    if updates.len() < 2 {
        return Ok(updates.pop());
    }
    sound(|| merge_updates_v1(&updates)?.encode_v1()).map(Some)
}
