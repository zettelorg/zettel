//! A whole document in bytes, for storage.

use std::collections::BTreeMap;
use std::ops::Range;

use super::error::{Fault, SnapshotError};
use super::update::scan;
use super::{ClientId, Config, DocEngine};

/// What the database holds for a page: at most one snapshot, and the updates that came after it in
/// the order they were applied.
#[derive(Debug, Clone, Default)]
pub struct Stored<'a> {
    pub snapshot: Option<&'a [u8]>,
    pub log: Vec<&'a [u8]>,
}

/// A document in one piece, **proven to load as the same document**.
///
/// Some crafted updates of 49 bytes are accepted and leave a document that cannot load its own
/// encoding. So the only way to a `Snapshot` is [`DocEngine::encode_snapshot`], which loads the
/// bytes again and compares. Whoever has one may delete the updates it replaces; while there is
/// none, the log is the only good copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    bytes: Vec<u8>,
}

impl Snapshot {
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Loads `bytes` into an engine of its own and compares it with `live`. `is_same_inside` looks
    /// at what the interface does not show.
    pub(super) fn prove<E: DocEngine>(
        live: &E,
        bytes: Vec<u8>,
        config: &Config,
        is_same_inside: impl FnOnce(&E, &E) -> Result<bool, Fault>,
    ) -> Result<Self, SnapshotError> {
        let stored = Stored {
            snapshot: Some(&bytes),
            log: Vec::new(),
        };
        let copy = E::load(ClientId::random(), &stored, config.clone())?;
        if live.state_vector()? != copy.state_vector()? {
            return Err(SnapshotError::Differs("state vector"));
        }
        if deletions(live, config)? != deletions(&copy, config)? {
            return Err(SnapshotError::Differs("set of deletions"));
        }
        if live.tree()? != copy.tree()? {
            return Err(SnapshotError::Differs("content"));
        }
        if !is_same_inside(live, &copy)? {
            return Err(SnapshotError::Differs("order"));
        }
        Ok(Self { bytes })
    }
}

type Deletions = BTreeMap<u64, Vec<Range<u64>>>;

/// Everything deleted in a document: all that its difference to itself holds.
fn deletions<E: DocEngine>(engine: &E, config: &Config) -> Result<Deletions, SnapshotError> {
    let unexpected = |error: String| SnapshotError::Fault(Fault::Failed(error));
    let own = engine.state_vector()?;
    let nothing_new = engine
        .diff(&own)
        .map_err(|error| unexpected(error.to_string()))?;
    let scan = scan(&nothing_new, config.limits.stored_structs)
        .map_err(|error| unexpected(error.to_string()))?;
    Ok(scan.deletions())
}

#[cfg(test)]
mod tests {
    use super::Snapshot;
    use crate::engine::{
        ClientId, Config, DocEngine, Edit, Element, OctoEngine, SnapshotError, TextRun,
    };

    fn document(text: &str) -> OctoEngine {
        let client = ClientId::new(1).unwrap();
        let mut engine = OctoEngine::create(client, Config::new([])).unwrap();
        let nodes = vec![Element::new("a").with_child(TextRun::new(text)).into()];
        let revision = engine.revision();
        engine.edit(revision, &Edit::ReplaceAll { nodes }).unwrap();
        engine
    }

    #[test]
    fn bytes_of_anything_else_are_no_snapshot() {
        let live = document("abc");
        let config = Config::new([]);
        let prove = |bytes: Vec<u8>| Snapshot::prove(&live, bytes, &config, |_, _| Ok(true));

        let bytes = live.encode_snapshot().unwrap().into_bytes();
        assert!(prove(bytes.clone()).is_ok());
        let cut = bytes[..bytes.len() - 1].to_vec();
        assert!(matches!(prove(cut), Err(SnapshotError::Unloadable(_))));
        // The same clocks with other letters, and then other clocks.
        let other = document("abd").encode_snapshot().unwrap().into_bytes();
        assert_eq!(prove(other), Err(SnapshotError::Differs("content")));
        let longer = document("abcd").encode_snapshot().unwrap().into_bytes();
        assert_eq!(prove(longer), Err(SnapshotError::Differs("state vector")));
    }
}
