//! The one place that talks to the document engine.

use bytes::Bytes;
use zettel_doc::engine::lib0::Reader;
use zettel_doc::engine::{
    AddedText, Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, Fault,
    LoadError, Stored, Tree, WireError,
};

use crate::put_back::{self, Correction, Placed};
use crate::room::EditRefused;
use crate::slot::Note;
use crate::update::{Difference, OriginalUpdate, StateVector, StoredUpdate};

/// The body of a page as the database has it.
#[derive(Debug, Clone, Default)]
pub struct StoredBody {
    pub snapshot: Option<Bytes>,
    /// Every entry after the snapshot.
    pub log: Vec<StoredUpdate>,
}

impl StoredBody {
    fn as_stored(&self) -> Stored<'_> {
        Stored {
            snapshot: self.snapshot.as_deref(),
            log: self.log.iter().map(StoredUpdate::as_bytes).collect(),
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        let log = self.log.iter().map(|entry| entry.as_bytes().len());
        self.snapshot.as_ref().map_or(0, Bytes::len) + log.sum::<usize>()
    }
}

/// Why edits of the server were not made.
#[derive(Debug)]
pub(crate) enum EditFailure {
    Refused {
        why: EditRefused,
        /// The document has some of the edits, and has to be loaded again.
        is_dirty: bool,
    },
    Fault(Fault),
}

/// The document of an open page.
#[derive(Debug)]
pub(crate) struct Document<E> {
    engine: E,
    /// The id that the server's own changes are written under.
    client: ClientId,
}

impl<E: DocEngine> Document<E> {
    pub(crate) fn load(
        body: &StoredBody,
        client: ClientId,
        config: Config,
    ) -> Result<Self, LoadError> {
        let engine = E::load(client, &body.as_stored(), config)?;
        Ok(Self { engine, client })
    }

    pub(crate) fn client(&self) -> ClientId {
        self.client
    }

    pub(crate) fn clients(&self) -> usize {
        self.engine.clients()
    }

    pub(crate) fn apply(
        &mut self,
        update: &OriginalUpdate,
        writer: ClientId,
    ) -> Result<Applied, ApplyError> {
        self.engine.apply_update(update.as_bytes(), writer)
    }

    /// The letters that an update of this client adds. Asked before it is applied.
    pub(crate) fn added_text(&self, update: &OriginalUpdate, client: ClientId) -> Vec<AddedText> {
        self.engine.added_text(update.as_bytes(), client)
    }

    pub(crate) fn state_vector(&self) -> Result<StateVector, Fault> {
        let state_vector = self.engine.state_vector()?;
        Ok(StateVector::new(state_vector.into()))
    }

    /// What somebody with this state vector lacks.
    pub(crate) fn difference(&self, to: &StateVector) -> Result<Difference, DiffError> {
        let difference = self.engine.diff(to.as_bytes())?;
        Ok(Difference::new(difference.into()))
    }

    /// Whether anything was ever written under this id.
    pub(crate) fn has_client(&self, client: ClientId) -> Result<bool, Fault> {
        let state_vector = self.engine.state_vector()?;
        let clients = clients_in(&state_vector).map_err(|e| Fault::Failed(e.to_string()))?;
        Ok(clients.contains(&client.get()))
    }

    /// Makes several edits, one after the other.
    pub(crate) fn edit(
        &mut self,
        plan: impl FnOnce(&Tree) -> Result<Vec<Edit>, EditRefused>,
    ) -> Result<Vec<OriginalUpdate>, EditFailure> {
        let refused = |why, is_dirty| EditFailure::Refused { why, is_dirty };
        let tree = self.engine.tree().map_err(EditFailure::Fault)?;
        let planned = plan(&tree).map_err(|why| refused(why, false))?;
        let mut revision = tree.revision();
        let mut updates: Vec<OriginalUpdate> = Vec::new();
        for edit in planned {
            let made = self.engine.edit(revision, &edit);
            let made = made.map_err(|error| match error {
                EditError::Refused(why) => refused(EditRefused::Refused(why), !updates.is_empty()),
                EditError::Fault(fault) => EditFailure::Fault(fault),
            })?;
            updates.extend(made.map(|update| OriginalUpdate::new(update.into())));
            revision = self.engine.revision();
        }
        Ok(updates)
    }

    /// Puts text back that was deleted unseen.
    pub(crate) fn put_back(
        &mut self,
        notes: &[Note],
    ) -> Result<(Vec<OriginalUpdate>, Vec<Placed>), EditFailure> {
        if notes.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut placed = Vec::new();
        let updates = self.edit(|tree| {
            let (edits, blocks) = put_back::plan(tree, notes);
            placed = blocks;
            Ok(edits)
        })?;
        Ok((updates, placed))
    }

    /// Takes out of blocks that were put back what its author has deleted after all.
    pub(crate) fn correct(
        &mut self,
        corrections: &[Correction],
    ) -> Result<Vec<OriginalUpdate>, EditFailure> {
        if corrections.is_empty() {
            return Ok(Vec::new());
        }
        self.edit(|tree| Ok(put_back::corrected(tree, corrections)))
    }

    /// Whether the text of the note is on the page, in the block that is named after it.
    pub(crate) fn has_in_place(&self, note: &Note) -> bool {
        let tree = self.engine.tree();
        tree.is_ok_and(|tree| put_back::is_in_place(&tree, note))
    }
}

/// The clients in a state vector: their number, then an id and a clock for each.
fn clients_in(state_vector: &[u8]) -> Result<Vec<u64>, WireError> {
    let mut reader = Reader::new(state_vector);
    let mut clients = Vec::new();
    for _ in 0..reader.uint()? {
        clients.push(reader.uint()?);
        reader.uint()?;
    }
    Ok(clients)
}
