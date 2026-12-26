//! What a document has of each client.

use std::collections::HashMap;

use super::update::Id;

/// How many clocks a document has of each client. It has them without gaps, so the first one that
/// is missing says it all.
///
/// The engine underneath knows this too, but only tells it for all clients at once.
#[derive(Debug, Clone, Default)]
pub(super) struct Clocks(HashMap<u64, u64>);

impl Clocks {
    pub(super) fn of(&self, client: u64) -> u64 {
        self.0.get(&client).copied().unwrap_or(0)
    }

    pub(super) fn has(&self, id: Id) -> bool {
        self.of(id.client) > id.clock
    }

    pub(super) fn raise(&mut self, client: u64, clock: u64) {
        if clock > 0 {
            let known = self.0.entry(client).or_insert(0);
            *known = clock.max(*known);
        }
    }

    /// How many clients have written something.
    pub(super) fn clients(&self) -> usize {
        self.0.len()
    }

    /// Whether a client has written something here that `known` has nothing of.
    pub(super) fn is_new_to(&self, known: &Self) -> bool {
        self.0.keys().any(|client| known.of(*client) == 0)
    }

    /// Takes over whatever `newer` has more of.
    pub(super) fn append(&mut self, newer: &Self) {
        for (client, clock) in &newer.0 {
            self.raise(*client, *clock);
        }
    }
}
