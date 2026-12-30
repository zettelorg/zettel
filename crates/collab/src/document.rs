//! The one place that talks to the document engine.

use std::time::Instant;

use bytes::Bytes;
use zettel_api::BodyPoint;
use zettel_doc::blocks::COMMENT_RANGE;
use zettel_doc::engine::lib0::Reader;
use zettel_doc::engine::{
    AddedText, Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, Fault,
    LoadError, Remains, Stored, TextRange, Tree, WireError, written,
};
use zettel_doc::markdown::Names;
use zettel_doc::words::{QuoteError, quoted};

use crate::note::Note;
use crate::put_back::{self, Placed, Withdrawal};
use crate::room::{EditRefused, ForLooks};
use crate::update::{Difference, OriginalUpdate, StateVector, StoredUpdate, trimmed};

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

/// The frame with the whole document, for somebody who has nothing yet.
///
/// When many people open a large page at once, all of them get the same bytes. To make them takes longer than to send
/// them, and each would be in memory for as long as somebody reads it.
#[derive(Debug, Clone)]
pub(crate) struct Whole {
    pub(crate) frame: Bytes,
    /// Everything up to here is in it, and stored.
    pub(crate) through: BodyPoint,
    pub(crate) until: Instant,
}

/// The document of an open page.
#[derive(Debug)]
pub(crate) struct Document<E> {
    engine: E,
    /// The id that the server's own changes are written under.
    client: ClientId,
    /// Kept for a moment, and only while nothing is written. So whatever changes the document forgets it.
    whole: Option<Whole>,
}

impl<E: DocEngine> Document<E> {
    pub(crate) fn load(
        body: &StoredBody,
        client: ClientId,
        config: Config,
    ) -> Result<Self, LoadError> {
        let engine = E::load(client, &body.as_stored(), config)?;
        Ok(Self {
            engine,
            client,
            whole: None,
        })
    }

    pub(crate) fn whole(&self) -> Option<&Whole> {
        self.whole.as_ref()
    }

    pub(crate) fn set_whole(&mut self, whole: Option<Whole>) {
        self.whole = whole;
    }

    /// The engine, for a change.
    fn change(&mut self) -> &mut E {
        self.whole = None;
        &mut self.engine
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
        self.change().apply_update(update.as_bytes(), writer)
    }

    /// The letters that an update of this client adds. Asked before it is applied. The document is read
    /// for it, which an account pays for: there is no other way to ask.
    pub(crate) fn added_text(
        &self,
        update: &OriginalUpdate,
        client: ClientId,
        pays: &mut ForLooks<'_>,
    ) -> Vec<AddedText> {
        self.engine.added_text(update.as_bytes(), client, pays)
    }

    pub(crate) fn state_vector(&self) -> Result<StateVector, Fault> {
        let state_vector = self.engine.state_vector()?;
        Ok(StateVector::new(trimmed(state_vector)))
    }

    /// What somebody with this state vector lacks.
    pub(crate) fn difference(&self, to: &StateVector) -> Result<Difference, DiffError> {
        let difference = self.engine.diff(to.as_bytes())?;
        Ok(Difference::new(trimmed(difference)))
    }

    /// Whether anything was ever written under this id.
    pub(crate) fn has_client(&self, client: ClientId) -> Result<bool, Fault> {
        let state_vector = self.engine.state_vector()?;
        let clients = clients_in(&state_vector).map_err(|e| Fault::Failed(e.to_string()))?;
        Ok(clients.contains(&client.get()))
    }

    /// The text that the mark of a comment thread between two places would lie on.
    pub(crate) fn words_between(&self, range: &TextRange) -> Result<Vec<String>, EditError> {
        self.engine.text_to_mark(range, COMMENT_RANGE)
    }

    /// The range whose text says `quote`, as the page is now.
    pub(crate) fn range_of(
        &self,
        quote: &str,
        names: &Names,
    ) -> Result<Result<TextRange, QuoteError>, EditError> {
        let tree = self.engine.tree()?;
        match quoted(&tree, names, quote) {
            Ok(places) => self.engine.range_between(tree.revision(), &places).map(Ok),
            Err(error) => Ok(Err(error)),
        }
    }

    /// Makes several edits, one after the other.
    pub(crate) fn edit(
        &mut self,
        plan: impl FnOnce(&Tree) -> Result<Vec<Edit>, EditRefused>,
    ) -> Result<Vec<OriginalUpdate>, EditFailure> {
        let refused = |why| EditFailure::Refused {
            why,
            is_dirty: false,
        };
        let tree = self.engine.tree().map_err(EditFailure::Fault)?;
        let planned = plan(&tree).map_err(refused)?;
        let made = self.make(&tree, planned.iter())?;
        Ok(made.into_iter().flatten().collect())
    }

    /// Makes edits that were planned from this tree. For each there is an update, if it changed
    /// anything.
    fn make<'a>(
        &mut self,
        tree: &Tree,
        edits: impl Iterator<Item = &'a Edit>,
    ) -> Result<Vec<Option<OriginalUpdate>>, EditFailure> {
        let mut revision = tree.revision();
        let mut updates: Vec<Option<OriginalUpdate>> = Vec::new();
        for edit in edits {
            let made = self.change().edit(revision, edit);
            let made = made.map_err(|error| match error {
                EditError::Refused(why) => EditFailure::Refused {
                    why: EditRefused::Refused(why),
                    is_dirty: updates.iter().any(Option::is_some),
                },
                EditError::Fault(fault) => EditFailure::Fault(fault),
            })?;
            updates.push(made.map(|update| OriginalUpdate::new(trimmed(update))));
            revision = self.engine.revision();
        }
        Ok(updates)
    }

    /// Puts text back that was deleted unseen.
    pub(crate) fn put_back(
        &mut self,
        notes: Vec<Note>,
    ) -> Result<(Vec<OriginalUpdate>, Vec<Placed>), EditFailure> {
        // Nearly always. The page is not even read.
        if notes.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let tree = self.engine.tree().map_err(EditFailure::Fault)?;
        let steps = put_back::plan(&tree, notes);
        let made = self.make(&tree, steps.iter().map(|(edit, _)| edit))?;
        let mut placed = Vec::new();
        for ((_, texts), update) in steps.into_iter().zip(&made) {
            let bytes = update.as_ref().map(OriginalUpdate::as_bytes);
            let written = written(bytes.unwrap_or_default());
            placed.extend(
                texts
                    .into_iter()
                    .zip(written)
                    .map(|(text, written)| Placed {
                        text: Remains::new(text),
                        written,
                    }),
            );
        }
        Ok((made.into_iter().flatten().collect(), placed))
    }

    /// Takes back letters that the server has written.
    pub(crate) fn withdraw(
        &mut self,
        withdrawals: &[Withdrawal],
    ) -> Result<Vec<OriginalUpdate>, Fault> {
        let mut updates = Vec::new();
        for Withdrawal { written, letters } in withdrawals {
            let update = self.change().withdraw(written, letters)?;
            updates.extend(update.map(|update| OriginalUpdate::new(trimmed(update))));
        }
        Ok(updates)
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
