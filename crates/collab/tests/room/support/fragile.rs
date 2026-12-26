//! An engine that breaks when it is asked to.

use std::ops::Range;

use zettel_doc::engine::{
    AddedText, Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, Fault,
    LoadError, OctoEngine, Revision, Snapshot, SnapshotError, Stored, Tree, Written,
};

/// Whoever types this breaks the document, as some crafted updates do.
pub(crate) const BOOM: &str = "BOOM";

/// The real engine, except that an update with [`BOOM`] in it takes effect and then fails.
#[derive(Debug)]
pub(crate) struct Fragile(OctoEngine);

impl DocEngine for Fragile {
    fn load(client: ClientId, stored: &Stored<'_>, config: Config) -> Result<Self, LoadError> {
        OctoEngine::load(client, stored, config).map(Self)
    }

    fn apply_update(&mut self, update: &[u8], writer: ClientId) -> Result<Applied, ApplyError> {
        let applied = self.0.apply_update(update, writer)?;
        let breaks = update
            .windows(BOOM.len())
            .any(|part| part == BOOM.as_bytes());
        if breaks {
            return Err(Fault::Failed(BOOM.to_owned()).into());
        }
        Ok(applied)
    }

    fn added_text(&self, update: &[u8], client: ClientId) -> Vec<AddedText> {
        self.0.added_text(update, client)
    }

    fn clients(&self) -> usize {
        self.0.clients()
    }

    fn state_vector(&self) -> Result<Vec<u8>, Fault> {
        self.0.state_vector()
    }

    fn diff(&self, state_vector: &[u8]) -> Result<Vec<u8>, DiffError> {
        self.0.diff(state_vector)
    }

    fn encode_snapshot(&self) -> Result<Snapshot, SnapshotError> {
        self.0.encode_snapshot()
    }

    fn revision(&self) -> Revision {
        self.0.revision()
    }

    fn tree(&self) -> Result<Tree, Fault> {
        self.0.tree()
    }

    fn edit(&mut self, at: Revision, edit: &Edit) -> Result<Option<Vec<u8>>, EditError> {
        self.0.edit(at, edit)
    }

    fn withdraw(
        &mut self,
        text: &Written,
        letters: &[Range<u64>],
    ) -> Result<Option<Vec<u8>>, Fault> {
        self.0.withdraw(text, letters)
    }
}
