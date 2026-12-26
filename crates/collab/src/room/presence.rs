//! Who is on the page, and where their cursor is.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use zettel_api::PresentPerson;
use zettel_doc::engine::{Awareness, AwarenessEntry, AwarenessUpdate, ClientId};

use super::log::Stored;
use crate::position::LogSeq;

/// The states that wait for one client: the oldest, so that it is shown at all while its owner goes on
/// typing, and the newest.
const WAITING: usize = 2;

#[derive(Debug, Default)]
pub(crate) struct Presence {
    /// What the others know, or are told next.
    shown: Awareness,
    /// States that point into text which is not stored yet, with the entry they wait for. An editor
    /// draws no cursor in text it does not have.
    waiting: BTreeMap<ClientId, VecDeque<(LogSeq, AwarenessEntry)>>,
    changed: BTreeMap<ClientId, AwarenessEntry>,
    last_sent: Option<Instant>,
}

/// Keeps nothing of a browser's state but the cursor, and says who it is. `None` if that is more than a
/// cursor has.
fn with_person(
    entry: &AwarenessEntry,
    person: &PresentPerson,
    most_bytes: usize,
) -> Option<AwarenessEntry> {
    let state = match entry.state() {
        None => None,
        Some(state) => {
            let state: Json = serde_json::from_str(state).unwrap_or_default();
            let cursor = state.get("cursor").cloned().unwrap_or_default();
            if cursor.to_string().len() > most_bytes {
                return None;
            }
            Some(json!({ "cursor": cursor, "user": person }).to_string())
        }
    };
    // It was read from valid JSON, and it stays valid.
    AwarenessEntry::new(entry.client(), entry.clock(), state).ok()
}

impl Presence {
    /// Takes what a browser said about itself. `needs` is the last entry that its own updates before
    /// this wait for.
    pub(crate) fn offer(
        &mut self,
        entry: &AwarenessEntry,
        person: &PresentPerson,
        needs: Option<LogSeq>,
        most_bytes: usize,
    ) {
        let Some(entry) = with_person(entry, person, most_bytes) else {
            return;
        };
        let Some(needs) = needs else {
            self.waiting.remove(&entry.client());
            return self.show(entry);
        };
        let waiting = self.waiting.entry(entry.client()).or_default();
        waiting.truncate(WAITING - 1);
        waiting.push_back((needs, entry));
    }

    /// Shows the states whose text is stored now.
    pub(crate) fn release(&mut self, stored: Stored) {
        let mut ready = Vec::new();
        for waiting in self.waiting.values_mut() {
            while let Some((_, entry)) = waiting.pop_front_if(|(needs, _)| stored.covers(*needs)) {
                ready.push(entry);
            }
        }
        self.waiting.retain(|_, waiting| !waiting.is_empty());
        ready.into_iter().for_each(|entry| self.show(entry));
    }

    fn show(&mut self, entry: AwarenessEntry) {
        if self.shown.apply(entry.clone()) {
            self.changed.insert(entry.client(), entry);
        }
    }

    pub(crate) fn leave(&mut self, client: ClientId) {
        self.waiting.remove(&client);
        if let Some(gone) = self.shown.remove(client) {
            let entries = gone.entries.into_iter();
            self.changed
                .extend(entries.map(|entry| (entry.client(), entry)));
        }
    }

    /// For somebody who has just come. `None` if nobody is there.
    pub(crate) fn everyone(&self) -> Option<AwarenessUpdate> {
        Some(self.shown.everyone()).filter(|update| !update.entries.is_empty())
    }

    /// The memory that this takes.
    pub(crate) fn held(&self) -> usize {
        let waiting = self.waiting.values().flatten().map(|(_, entry)| entry);
        let entries = waiting.chain(self.changed.values());
        self.shown.bytes() + entries.map(AwarenessEntry::bytes).sum::<usize>()
    }

    /// When the next message is due.
    pub(crate) fn deadline(&self, now: Instant, every: Duration) -> Option<Instant> {
        let next = self.last_sent.map_or(now, |last| last + every);
        (!self.changed.is_empty()).then_some(next)
    }

    /// What has changed since the last message.
    pub(crate) fn take_changed(&mut self, now: Instant) -> Vec<AwarenessEntry> {
        self.last_sent = Some(now);
        std::mem::take(&mut self.changed).into_values().collect()
    }
}
