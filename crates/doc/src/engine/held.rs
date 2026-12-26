//! Counts the updates that wait for others.

use std::collections::BTreeMap;

use super::update::UpdateScan;

/// How many updates wait for others that have not arrived, and their bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub updates: usize,
    pub bytes: usize,
}

#[derive(Debug)]
struct Waiting {
    /// Where it is in the log the document was loaded from, if it came from there.
    log_entries: Vec<usize>,
    bytes: usize,
    /// The clock each client has to reach before all of the update has taken effect.
    ends: BTreeMap<u64, u64>,
}

/// The updates that wait. The engine keeps their content in one piece and does not say how much
/// there is.
#[derive(Debug, Default)]
pub(super) struct HeldUpdates(Vec<Waiting>);

impl HeldUpdates {
    pub(super) fn total(&self) -> Held {
        Held {
            updates: self.0.len(),
            bytes: self.0.iter().map(|waiting| waiting.bytes).sum(),
        }
    }

    pub(super) fn log_entries(&self) -> Vec<usize> {
        let mut entries: Vec<_> = self
            .0
            .iter()
            .flat_map(|w| &w.log_entries)
            .copied()
            .collect();
        entries.sort_unstable();
        entries
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Forgets the updates that have taken effect in a document that has every clock below
    /// `known`, and adds this one unless it has. Returns whether it waits. One that arrives twice
    /// counts once: clients send again what they do not know to be saved.
    pub(super) fn settle(
        &mut self,
        scan: &UpdateScan,
        bytes: usize,
        log_entry: Option<usize>,
        known: impl Fn(u64) -> u64,
    ) -> bool {
        let waits = |ends: &BTreeMap<u64, u64>| ends.iter().any(|(c, end)| *end > known(*c));
        self.0.retain(|waiting| waits(&waiting.ends));
        let ends = scan.ends();
        let new_waits = waits(&ends);
        if !new_waits {
            return false;
        }
        let mut waiting = self.0.iter_mut();
        match waiting.find(|waiting| waiting.bytes == bytes && waiting.ends == ends) {
            Some(same) => same.log_entries.extend(log_entry),
            None => self.0.push(Waiting {
                log_entries: log_entry.into_iter().collect(),
                bytes,
                ends,
            }),
        }
        true
    }
}
