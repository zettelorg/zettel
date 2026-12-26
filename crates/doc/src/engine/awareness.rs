//! Awareness: who is on a page and where their cursor is. It is never stored.

use std::collections::{BTreeMap, VecDeque};

use serde_json::Value as Json;

use super::client::ClientId;
use super::lib0::{Reader, WireError, write_buffer, write_uint};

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
        if clock > super::lib0::MAX_SAFE_INTEGER {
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

impl AwarenessEntry {
    /// Roughly the memory that it takes in a map.
    #[must_use]
    pub fn bytes(&self) -> usize {
        2 * size_of::<Self>() + self.state.as_ref().map_or(0, String::capacity)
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

/// How many clients that have left are remembered.
const GONE: usize = 1_024;

/// The clients that are on a page, by the rules of y-protocols.
///
/// It takes whatever it is given. A client re-sends the states of others, so the caller decides
/// whose entry a socket may change, and passes on that one alone.
#[derive(Debug, Clone, Default)]
pub struct Awareness {
    present: BTreeMap<ClientId, AwarenessEntry>,
    /// The last clock of those that have left, so that a state that was under way when they did
    /// does not bring them back. The oldest is first.
    gone: VecDeque<(ClientId, u64)>,
}

impl Awareness {
    /// Takes an entry over, unless a newer one is known. Returns whether it did, which is when the
    /// other clients have to hear of it.
    pub fn apply(&mut self, entry: AwarenessEntry) -> bool {
        let last_clock = self.last_clock(entry.client);
        if entry.state.is_none() {
            let is_news =
                self.present.contains_key(&entry.client) && Some(entry.clock) >= last_clock;
            if is_news {
                self.forget(entry.client, entry.clock);
            }
            return is_news;
        }
        let is_news = last_clock.is_none_or(|last| entry.clock > last);
        if is_news {
            self.gone.retain(|(client, _)| *client != entry.client);
            self.present.insert(entry.client, entry);
        }
        is_news
    }

    /// Removes a client that has gone, and returns what tells the others.
    pub fn remove(&mut self, client: ClientId) -> Option<AwarenessUpdate> {
        let clock = self.present.get(&client)?.clock;
        self.forget(client, clock);
        let state = None;
        Some(AwarenessUpdate {
            entries: vec![AwarenessEntry {
                client,
                clock,
                state,
            }],
        })
    }

    fn last_clock(&self, client: ClientId) -> Option<u64> {
        let present = self.present.get(&client).map(|entry| entry.clock);
        let mut gone = self.gone.iter();
        present.or_else(|| {
            gone.find(|(gone, _)| *gone == client)
                .map(|(_, clock)| *clock)
        })
    }

    fn forget(&mut self, client: ClientId, clock: u64) {
        self.present.remove(&client);
        self.gone.push_back((client, clock));
        if self.gone.len() > GONE {
            self.gone.pop_front();
        }
    }

    /// Roughly the memory that it takes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        let present = self.present.values().map(AwarenessEntry::bytes);
        present.sum::<usize>() + self.gone.capacity() * size_of::<(ClientId, u64)>()
    }

    /// Everyone on the page, for a client that joins.
    #[must_use]
    pub fn everyone(&self) -> AwarenessUpdate {
        AwarenessUpdate {
            entries: self.present.values().cloned().collect(),
        }
    }
}
