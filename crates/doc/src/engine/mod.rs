//! The document engine: holds, merges, inspects and changes the Yjs documents that browsers edit.
//!
//! [`DocEngine`] is what the rest of the server sees, and [`OctoEngine`] is the engine behind it,
//! built on `y-octo`. Only the `octo` module names that crate, so it can be exchanged.
//!
//! # A page, from load to snapshot
//!
//! ```
//! use zettel_doc::engine::{
//!     Applied, ClientId, Config, DocEngine, Edit, Element, NodePath, OctoEngine, Stored, TextRun,
//! };
//!
//! // A new page gets its first content on the server.
//! let config = Config::new(["line"]);
//! let writer = ClientId::random();
//! let mut page = OctoEngine::create(writer, config.clone())?;
//! let line = Element::new("line").with_child(TextRun::new("Hello"));
//! let update = page.edit(page.revision(), &Edit::Insert {
//!     parent: NodePath::ROOT,
//!     index: 0,
//!     nodes: vec![line.into()],
//! })?;
//! let snapshot = page.encode_snapshot()?;
//!
//! // Later it is loaded from what the database has.
//! let stored = Stored { snapshot: Some(snapshot.as_bytes()), log: Vec::new() };
//! let mut room = OctoEngine::load(ClientId::random(), &stored, config)?;
//! assert_eq!(room.tree()?, page.tree()?);
//!
//! // Bytes that bring nothing new are neither stored nor sent on.
//! let applied = room.apply_update(&update.expect("a line was added"), writer)?;
//! assert!(matches!(applied, Applied::Unchanged { .. }));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Rules for the caller
//!
//! - After a [`Fault`] of any method, drop the engine and load the page again from what is stored.
//!   Do not store the update that caused it. It was the fault of whoever sent that update.
//! - **Store and relay a peer's update as the bytes that arrived**, never as something this engine
//!   encoded. An update names what its author deleted. In a difference between two states, those
//!   deletions are mixed with what died along with them unseen, and the editors can no longer
//!   rescue text that was typed into a block somebody else removed. [`DocEngine::diff`] is such a
//!   difference: it brings a new client up to date, and is not for one that reconnects with edits
//!   of its own.
//! - Store and relay the `cleanup` that comes with an update as well, after the update.
//! - Put back the text that an update killed `unseen`, and keep the [`UnseenText`] for as long as its
//!   author may not have heard of it. If a later update has `erased` some of it, whether it changed
//!   the document or not, take that out of what was put back: [`UnseenText::erase`].
//! - **Relay nothing before it is stored**, and to everybody in the order of the log. Then no honest
//!   update ever builds on something the document lacks, and the engine refuses all that do.
//! - Give each connected browser a client id that nobody else writes under, and name it with every
//!   update. Loading does not check whose content is whose.
//! - [`DocEngine::clients`] only grows. Long before it reaches [`Limits::clients`], replace the
//!   document by a new one with the same content, when nobody is on the page.
//! - Every method may take long on a large page, so none belongs on an async worker thread for
//!   documents of several megabytes. `encode_snapshot` does the most: it loads the whole page.
//!
//! # What the engine does not do
//!
//! `y-octo` 0.5.0 leaves some format markers behind that Yjs removes, when one update deletes both
//! text and a marker. Text is never affected. Of the clients, only one that has sent nothing since
//! it joined can show different formatting, until it does or reloads.
//!
//! What a crafted update puts next to something that was deleted before the page was loaded is not
//! checked, because finding out what that was takes long. In a build with debug assertions `y-octo`
//! may then panic when somebody deletes it. A release build does not.

mod anchor;
mod awareness;
mod client;
mod clocks;
mod config;
mod edit;
mod error;
mod graves;
mod late;
pub mod lib0;
mod limits;
mod looks;
mod mark;
mod named;
mod nodes;
mod octo;
mod order;
mod places;
mod protocol;
mod ranges;
mod remains;
mod size;
mod snapshot;
mod tree;
mod unseen;
mod update;
mod value;
mod weight;
mod written;

use std::ops::Range;

pub use anchor::{Anchor, RangeLimit, TextRange};
pub use awareness::{Awareness, AwarenessEntry, AwarenessUpdate};
pub use client::ClientId;
pub use config::{Config, MarkHolders, TextHolders};
pub use edit::{Beside, Edit, NodePath, TextPlace};
pub use error::{
    ApplyError, DiffError, EditError, EditRefusal, Fault, LoadError, Refusal, SnapshotError,
};
pub use lib0::{MAX_SAFE_INTEGER, WireError};
pub use limits::{Limits, MessageLimits};
pub use looks::Pays;
pub use mark::{Mark, MarkName, MarkValue, Marks};
pub use named::names_in;
pub use octo::OctoEngine;
pub use protocol::{Message, MessageError, MessagePart};
pub use remains::Remains;
pub use snapshot::{Snapshot, Stored};
pub use tree::{Element, Node, Revision, TextRun, Tree};
pub use unseen::{AddedText, Erased, Stands, UnseenText};
pub use value::{AttrValue, Attributes, Number, OpaqueValue};
pub(crate) use weight::PER_THING;
pub use weight::{UpdateWeight, weigh_document, weigh_stored, weigh_update};
pub use written::{Written, written};

/// What an update did to the document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum Applied {
    /// Nothing: the document had all of it. There is nothing to store or send on.
    Unchanged {
        /// As below.
        erased: Erased,
    },
    /// Store the bytes that were applied as they came, then `cleanup`, and relay both once they are
    /// stored.
    Changed {
        /// An update by the engine, which tidies up after this one.
        cleanup: Option<Vec<u8>>,
        /// Text that this update killed without its author knowing of it, as it read, and then text
        /// that it brought for a place that is gone. Put it back: nobody has decided to delete it.
        /// It is empty for nearly every update.
        unseen: Vec<UnseenText>,
        /// What this update deletes by name and was dead before. Take it out of any earlier
        /// `unseen`, and out of what was put back.
        erased: Erased,
    },
}

/// One document, held in memory.
///
/// All bytes are Yjs' V1 encoding, the one y-websocket sends.
pub trait DocEngine: Sized + Send {
    /// An empty document.
    ///
    /// # Errors
    ///
    /// Only for a fault in the engine.
    fn create(client: ClientId, config: Config) -> Result<Self, Fault> {
        match Self::load(client, &Stored::default(), config) {
            Ok(engine) => Ok(engine),
            Err(LoadError::Fault(fault)) => Err(fault),
            Err(error) => Err(Fault::Failed(error.to_string())),
        }
    }

    /// The document that is stored. `client` writes the server's own changes and has to be new
    /// each time.
    ///
    /// # Errors
    ///
    /// When a part of it cannot be read. Keep all of it: the page needs looking after.
    fn load(client: ClientId, stored: &Stored<'_>, config: Config) -> Result<Self, LoadError>;

    /// Applies an update from a peer, who writes under the id `writer`. Keep `update`: these bytes,
    /// and nothing the engine returns, are what to store and relay.
    ///
    /// # Errors
    ///
    /// A [`Refusal`] leaves the document as it was. After a [`Fault`] the document may hold half of
    /// the update; only a crafted update causes one. Both are always the doing of this peer.
    fn apply_update(&mut self, update: &[u8], writer: ClientId) -> Result<Applied, ApplyError>;

    /// Every letter that an update adds under the id of this client and this document does not have,
    /// also what the same update deletes again and what it brings for a place that is gone. Each piece
    /// has the clock of its first letter, and they come in the order of their clocks. Each says whether it
    /// was written directly behind the one before, as one text with it.
    ///
    /// Ask before applying the update. One that only repeats what is known adds nothing, and neither
    /// does one that is not valid. The answer is never longer than the update.
    ///
    /// Where a string does not follow the one before it, the document is read to see what stands
    /// between the two: a few times at most for one update, and up to the whole page each time.
    /// `pays` is asked before each of these, and what it does not pay for is not read: see [`Pays`].
    fn added_text(&self, update: &[u8], client: ClientId, pays: &mut dyn Pays) -> Vec<AddedText>;

    /// How many client ids have ever written in the document.
    fn clients(&self) -> usize;

    /// How far this document has come, for a peer to answer with what is missing.
    ///
    /// # Errors
    ///
    /// Only for a fault in the engine.
    fn state_vector(&self) -> Result<Vec<u8>, Fault>;

    /// Everything a peer with this state vector lacks, for a client that has just opened the page.
    ///
    /// Do not relay it in place of the updates it covers, nor send it to a client that reconnects
    /// with edits of its own: it no longer tells what each author deleted. See the rules in the
    /// [module's documentation](self).
    ///
    /// # Errors
    ///
    /// When the state vector cannot be read.
    fn diff(&self, state_vector: &[u8]) -> Result<Vec<u8>, DiffError>;

    /// The whole document, proven to load again as it is now.
    ///
    /// # Errors
    ///
    /// The document can still be used, but the log must be kept.
    fn encode_snapshot(&self) -> Result<Snapshot, SnapshotError>;

    /// Which state the document is in, for an edit that was not planned from a tree.
    fn revision(&self) -> Revision;

    /// The content. [`read`](crate::blocks::read()) makes blocks of it.
    ///
    /// # Errors
    ///
    /// Only for a fault in the engine.
    fn tree(&self) -> Result<Tree, Fault>;

    /// The text that a mark between the two ends of `range` would lie on, piece by piece in the order of
    /// the document. It changes nothing.
    ///
    /// # Errors
    ///
    /// An [`EditRefusal`] as [`Edit::AddMark`] has it for such a range and `most`, whatever marks are there.
    fn text_to_mark(&self, range: &TextRange, most: RangeLimit) -> Result<Vec<String>, EditError>;

    /// The range between two places of the tree with the revision `at`, held by its letters: from before the first
    /// one, which stands behind the start, to after the last one, which stands in front of the end. So what others
    /// type right beside it is not in it, as with a range that somebody selects in an editor.
    ///
    /// # Errors
    ///
    /// [`EditRefusal::Outdated`] if the document has changed since, [`EditRefusal::EmptyRange`] for a start or an
    /// end with no letter of its text on that side, and other refusals for places that are none.
    fn range_between(
        &self,
        at: Revision,
        places: &Range<TextPlace>,
    ) -> Result<TextRange, EditError>;

    /// Makes one change and returns the update to store and broadcast, or `None` when the document
    /// already was as asked.
    ///
    /// `at` is the revision of the tree the edit was planned from. If the document has changed since,
    /// a path could lead to another block, and replacing that would destroy what somebody has just
    /// typed, so the edit is refused. Marks are the exception: anchors stay with their text. For a
    /// plan of several edits, pass the current [`DocEngine::revision`] to each after the first, and
    /// let nothing else happen in between.
    ///
    /// # Errors
    ///
    /// An [`EditRefusal`] leaves the document as it was.
    fn edit(&mut self, at: Revision, edit: &Edit) -> Result<Option<Vec<u8>>, EditError>;

    /// Deletes letters that an engine has written into this document, now or before it was loaded: the
    /// very letters, wherever they are, and nothing that anybody else has written. If their element has
    /// nothing else in it, that goes too. `text` is from [`written()`]. Returns the update to store and
    /// broadcast, or `None` when nothing of it is there any more.
    ///
    /// It does not read the page, so it costs little on a large one.
    ///
    /// # Errors
    ///
    /// Only for a fault in the engine.
    fn withdraw(
        &mut self,
        text: &Written,
        letters: &[Range<u64>],
    ) -> Result<Option<Vec<u8>>, Fault>;
}
