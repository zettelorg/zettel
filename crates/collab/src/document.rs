//! The one place that talks to the document engine.

use bytes::Bytes;
use zettel_doc::engine::lib0::Reader;
use zettel_doc::engine::{
    Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, Fault, LoadError,
    Stored, Tree, UnseenRanges, UnseenText, WireError, unseen_text,
};

use crate::put_back;
use crate::room::EditRefused;
use crate::update::{Difference, OriginalUpdate, StateVector, StoredUpdate};

/// The body of a page as the database has it.
#[derive(Debug, Clone, Default)]
pub struct StoredBody {
    pub snapshot: Option<Bytes>,
    /// Every entry after the snapshot.
    pub log: Vec<StoredUpdate>,
}

impl StoredBody {
    /// The body with what is not saved yet behind it.
    fn with<'a>(&'a self, unsaved: &'a [OriginalUpdate]) -> Stored<'a> {
        let log = self.log.iter().map(StoredUpdate::as_bytes);
        Stored {
            snapshot: self.snapshot.as_deref(),
            log: log
                .chain(unsaved.iter().map(OriginalUpdate::as_bytes))
                .collect(),
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        let log = self.log.iter().map(|entry| entry.as_bytes().len());
        self.snapshot.as_ref().map_or(0, Bytes::len) + log.sum::<usize>()
    }
}

/// Which text did an update delete that its author had not seen? Only a document loaded without that
/// update can tell, so the server answers this away from the room, which waits.
#[derive(Debug, Clone)]
pub struct UnseenQuestion {
    /// What was not saved when the update came.
    pub(crate) unsaved: Vec<OriginalUpdate>,
    pub(crate) update: OriginalUpdate,
    pub(crate) ranges: UnseenRanges,
    pub(crate) config: Config,
}

impl UnseenQuestion {
    /// Answers it with what the log holds at any moment since. It loads the whole document.
    ///
    /// # Errors
    ///
    /// When the document cannot be read, which was possible a moment ago.
    pub fn answer(&self, body: &StoredBody) -> Result<Vec<UnseenText>, Fault> {
        let before = body.with(&self.unsaved);
        let update = self.update.as_bytes();
        unseen_text(&before, update, &self.ranges, self.config.clone())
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
        let engine = E::load(client, &body.with(&[]), config)?;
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

    /// The characters in the update that the document does not have.
    pub(crate) fn new_text(&self, update: &OriginalUpdate) -> String {
        self.engine.new_text(update.as_bytes())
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
        texts: &[UnseenText],
    ) -> Result<Vec<OriginalUpdate>, EditFailure> {
        self.edit(|tree| Ok(put_back::plan(tree, texts)))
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
