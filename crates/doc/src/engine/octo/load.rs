//! Loads a document from what is stored.

use std::sync::{Arc, PoisonError};

use y_octo::{ReadLimits, Update};

use super::{Commit, OctoEngine, STEPS_PER_STRUCT, contained, read, read_limits, scan_own};
use crate::engine::clocks::Clocks;
use crate::engine::error::{Fault, LoadError};
use crate::engine::order::News;
use crate::engine::snapshot::Stored;
use crate::engine::update::UpdateScan;

/// Why a part of what is stored cannot be loaded.
enum Unreadable {
    /// It would be the same with nothing else in the document.
    Part(String),
    Document(Fault),
}

impl From<Fault> for Unreadable {
    fn from(fault: Fault) -> Self {
        Self::Document(fault)
    }
}

impl Unreadable {
    fn of_part(self, part: impl FnOnce(String) -> LoadError) -> LoadError {
        match self {
            Self::Part(reason) => part(reason),
            Self::Document(fault) => fault.into(),
        }
    }
}

impl OctoEngine {
    pub(super) fn load_stored(&mut self, stored: &Stored<'_>) -> Result<(), LoadError> {
        let limits = &self.config.limits;
        let steps = limits.update_structs.saturating_mul(STEPS_PER_STRUCT);
        let stored_steps = limits.stored_structs.saturating_mul(STEPS_PER_STRUCT);
        let limits = read_limits(limits.stored_bytes, limits.stored_structs);

        self.doc.set_max_remote_integration_steps(stored_steps);
        if let Some(snapshot) = stored.snapshot {
            let loaded = decode(snapshot, &limits).and_then(|update| self.take_whole(update));
            loaded.map_err(|error| error.of_part(LoadError::Snapshot))?;
        }
        self.subscribe();
        for (index, update) in stored.log.iter().enumerate() {
            let loaded = self.load_entry(update, &limits);
            loaded
                .map_err(|error| error.of_part(|reason| LoadError::LogEntry { index, reason }))?;
        }
        self.doc.set_max_remote_integration_steps(steps);
        Ok(())
    }

    /// Applies an update as if it came from a peer, so that the engine knows as much about it. Only
    /// that nothing of it is refused.
    fn load_entry(&mut self, bytes: &[u8], limits: &ReadLimits) -> Result<(), Unreadable> {
        let update = decode(bytes, limits)?;
        let Some((found, news)) = self.look_at_entry(bytes) else {
            self.take_whole(update)?;
            self.take_commits();
            return Ok(());
        };
        let done = self.integrate(update, bytes, &found, news);
        done.map(drop).map_err(in_part)
    }

    /// `None` for what the engine would refuse now. It has been stored all the same.
    fn look_at_entry<'u>(&mut self, bytes: &'u [u8]) -> Option<(UpdateScan<'u>, News)> {
        let found = scan_own(bytes).ok()?;
        let news = self.check_order(&found).ok()?;
        Some((found, news))
    }

    /// Applies an update without looking at it.
    fn take_whole(&mut self, update: Update) -> Result<(), Unreadable> {
        let applied = contained(|| self.doc.apply_update(update)).map_err(in_part)?;
        applied.map_err(|error| Unreadable::Part(error.to_string()))?;
        self.check_nothing_waits().map_err(in_part)?;
        Ok(self.look_anew()?)
    }

    /// Finds out what the document has, when the updates did not tell.
    pub(super) fn look_anew(&mut self) -> Result<(), Fault> {
        let mut clocks = Clocks::default();
        for (client, clock) in contained(|| self.doc.get_state_vector())?.iter() {
            clocks.raise(*client, *clock);
        }
        self.loaded = clocks.clone();
        self.clocks = clocks;
        let nodes = read::all_nodes(&self.root, self.config.limits.nesting)?;
        self.nodes.append(nodes);
        Ok(())
    }

    /// From here on every change is reported.
    fn subscribe(&mut self) {
        let commits = Arc::clone(&self.commits);
        let subscription = self.doc.subscribe(move |event| {
            let mut commits = commits.lock().unwrap_or_else(PoisonError::into_inner);
            commits.push(Commit::new(event));
        });
        self.subscription = Some(subscription);
    }
}

fn decode(bytes: &[u8], limits: &ReadLimits) -> Result<Update, Unreadable> {
    contained(|| Update::decode_v1_with_limits(bytes, limits))
        .map_err(in_part)?
        .map_err(|error| Unreadable::Part(error.to_string()))
}

fn in_part(fault: Fault) -> Unreadable {
    Unreadable::Part(fault.to_string())
}
