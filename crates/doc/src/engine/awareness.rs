//! Awareness: who is on a page and where their cursor is. It is never stored.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use super::client::ClientId;
use super::wire::{Reader, WireError, write_buffer, write_uint};

/// The state of one client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwarenessEntry {
    client: ClientId,
    clock: u64,
    state: Option<String>,
}

impl AwarenessEntry {
    /// `state` is a JSON object, or `None` for a client that has left.
    ///
    /// # Errors
    ///
    /// When `state` is not a JSON object, on which every browser would throw, or when `clock` is
    /// larger than JavaScript can hold.
    pub fn new(client: ClientId, clock: u64, state: Option<String>) -> Result<Self, WireError> {
        if clock > super::wire::MAX_SAFE_INTEGER {
            return Err(WireError::NumberTooLarge);
        }
        let state = match state {
            Some(text) => json_object(&text)?.then_some(text),
            None => None,
        };
        Ok(Self {
            client,
            clock,
            state,
        })
    }

    #[must_use]
    pub fn client(&self) -> ClientId {
        self.client
    }

    #[must_use]
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// The state as JSON text, `None` for a client that has left.
    #[must_use]
    pub fn state(&self) -> Option<&str> {
        self.state.as_deref()
    }
}

/// `false` for `null`.
fn json_object(text: &str) -> Result<bool, WireError> {
    let value =
        serde_json::from_str(text).map_err(|error| WireError::InvalidJson(error.to_string()))?;
    match value {
        Json::Null => Ok(false),
        Json::Object(_) => Ok(true),
        Json::Bool(_) | Json::Number(_) | Json::String(_) | Json::Array(_) => Err(
            WireError::InvalidJson("the state of a client is an object".to_owned()),
        ),
    }
}

/// The states of some clients, as `encodeAwarenessUpdate` of y-protocols writes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AwarenessUpdate {
    pub entries: Vec<AwarenessEntry>,
}

impl AwarenessUpdate {
    /// Decodes the inside of an awareness message.
    ///
    /// # Errors
    ///
    /// When the bytes are anything but one update that names every client once.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut reader = Reader::new(bytes);
        let mut entries = BTreeMap::new();
        for _ in 0..reader.uint()? {
            let client = ClientId::new(reader.uint()?).ok_or(WireError::NumberTooLarge)?;
            let clock = reader.uint()?;
            let state = reader.string()?.to_owned();
            let entry = AwarenessEntry::new(client, clock, Some(state))?;
            if entries.insert(client, entry).is_some() {
                return Err(WireError::DuplicateClient(client.get()));
            }
        }
        reader.finish()?;
        Ok(Self {
            entries: entries.into_values().collect(),
        })
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_uint(&mut out, self.entries.len() as u64);
        for entry in &self.entries {
            write_uint(&mut out, entry.client.get());
            write_uint(&mut out, entry.clock);
            write_buffer(&mut out, entry.state().unwrap_or("null").as_bytes());
        }
        out
    }
}

/// The clients that are on a page, by the rules of y-protocols.
///
/// It takes whatever it is given. A client re-sends the states of others, so the caller decides
/// whose entry a socket may change, and passes on that one alone.
#[derive(Debug, Clone, Default)]
pub struct Awareness {
    present: BTreeMap<ClientId, AwarenessEntry>,
}

impl Awareness {
    /// Takes an entry over, unless a newer one is known. Returns whether it did, which is when the
    /// other clients have to hear of it.
    pub fn apply(&mut self, entry: AwarenessEntry) -> bool {
        let is_news = match self.present.get(&entry.client) {
            Some(known) if entry.state.is_none() => entry.clock >= known.clock,
            Some(known) => entry.clock > known.clock,
            None => entry.state.is_some(),
        };
        if is_news {
            if entry.state.is_some() {
                self.present.insert(entry.client, entry);
            } else {
                self.present.remove(&entry.client);
            }
        }
        is_news
    }

    /// Removes a client that has gone, and returns what tells the others.
    pub fn remove(&mut self, client: ClientId) -> Option<AwarenessUpdate> {
        let gone = self.present.remove(&client)?;
        let entry = AwarenessEntry {
            state: None,
            ..gone
        };
        Some(AwarenessUpdate {
            entries: vec![entry],
        })
    }

    /// Everyone on the page, for a client that joins.
    #[must_use]
    pub fn everyone(&self) -> AwarenessUpdate {
        AwarenessUpdate {
            entries: self.present.values().cloned().collect(),
        }
    }
}
