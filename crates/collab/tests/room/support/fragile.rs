//! An engine that breaks when it is asked to.

use std::ops::Range;

use zettel_doc::engine::{
    AddedText, Applied, ApplyError, ClientId, Config, DiffError, DocEngine, Edit, EditError, Fault,
    LoadError, OctoEngine, Pays, RangeLimit, Revision, Snapshot, SnapshotError, Stored, TextPlace,
    TextRange, Tree, Written,
};

/// Whoever types this breaks the document, as some crafted updates do.
pub(crate) const BOOM: &str = "BOOM";

/// Whoever asks which words a mark would lie on finds the document broken while this is on the page.
pub(crate) const CRACK: &str = "CRACK";

/// The real engine, except that an update with [`BOOM`] in it takes effect and then fails, and that its
/// memory does not count when somebody measures what it is in.
#[derive(Debug)]
pub(crate) struct Fragile(Option<OctoEngine>);

impl Fragile {
    fn engine(&self) -> &OctoEngine {
        self.0.as_ref().unwrap()
    }

    fn engine_mut(&mut self) -> &mut OctoEngine {
        self.0.as_mut().unwrap()
    }
}

impl Drop for Fragile {
    fn drop(&mut self) {
        let engine = self.0.take();
        allocation_counter::opt_out(|| drop(engine));
    }
}

impl DocEngine for Fragile {
    fn load(client: ClientId, stored: &Stored<'_>, config: Config) -> Result<Self, LoadError> {
        OctoEngine::load(client, stored, config).map(|engine| Self(Some(engine)))
    }

    fn apply_update(&mut self, update: &[u8], writer: ClientId) -> Result<Applied, ApplyError> {
        let applied = self.engine_mut().apply_update(update, writer)?;
        let breaks = update
            .windows(BOOM.len())
            .any(|part| part == BOOM.as_bytes());
        if breaks {
            return Err(Fault::Failed(BOOM.to_owned()).into());
        }
        Ok(applied)
    }

    fn added_text(&self, update: &[u8], client: ClientId, pays: &mut dyn Pays) -> Vec<AddedText> {
        self.engine().added_text(update, client, pays)
    }

    fn clients(&self) -> usize {
        self.engine().clients()
    }

    fn state_vector(&self) -> Result<Vec<u8>, Fault> {
        self.engine().state_vector()
    }

    fn diff(&self, state_vector: &[u8]) -> Result<Vec<u8>, DiffError> {
        self.engine().diff(state_vector)
    }

    fn encode_snapshot(&self) -> Result<Snapshot, SnapshotError> {
        self.engine().encode_snapshot()
    }

    fn revision(&self) -> Revision {
        self.engine().revision()
    }

    fn tree(&self) -> Result<Tree, Fault> {
        self.engine().tree()
    }

    fn text_to_mark(&self, range: &TextRange, most: RangeLimit) -> Result<Vec<String>, EditError> {
        let words = self.engine().text_to_mark(range, most)?;
        if words.iter().any(|words| words.contains(CRACK)) {
            return Err(Fault::Failed(CRACK.to_owned()).into());
        }
        Ok(words)
    }

    fn range_between(
        &self,
        at: Revision,
        places: &Range<TextPlace>,
    ) -> Result<TextRange, EditError> {
        self.engine().range_between(at, places)
    }

    fn edit(&mut self, at: Revision, edit: &Edit) -> Result<Option<Vec<u8>>, EditError> {
        self.engine_mut().edit(at, edit)
    }

    fn withdraw(
        &mut self,
        text: &Written,
        letters: &[Range<u64>],
    ) -> Result<Option<Vec<u8>>, Fault> {
        self.engine_mut().withdraw(text, letters)
    }
}
