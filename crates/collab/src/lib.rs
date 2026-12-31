//! An open page as a state machine: who is on it, what is saved when, and what everybody is told.
//!
//! A [`Room`] does no I/O, has no clock and starts no task. The server tells it what happens
//! ([`Input`]) and does what it answers ([`Output`]). So a crash is a value that is dropped, a race is
//! an order of inputs, and both are ordinary property tests (`tests/model.rs`).
//!
//! # What it promises
//!
//! **When a person is told "Saved", the text is stored, and no text is lost without somebody having
//! decided so.** Everything here follows from one rule: *nobody receives an edit before it is
//! stored*. So nobody holds somebody else's unsaved edit, and a crash can lose only what its own
//! author still has and sends again.
//!
//! The types keep the rule where they can:
//!
//! - An [`OriginalUpdate`] cannot be put into a frame. A [`StoredUpdate`] can, and only the end of the
//!   very batch that was handed out turns one into the other.
//! - A [`Difference`] is not an [`OriginalUpdate`]: it no longer tells what its authors deleted, so it
//!   can be sent to somebody who opens the page and cannot be stored.
//! - A [`Position`] has no order. A backup that was restored gives the same number to another entry,
//!   so only the log can tell what came first: [`LogView::catch_up`].
//!
//! # The way of an edit
//!
//! ```text
//! Frame ─▶ Room ─▶ SaveSlot ─▶ Batch ─▶ the database ─▶ BatchOutcome ─▶ Room ─▶ everybody
//! ```
//!
//! # What the server around it has to do
//!
//! - Carry out the outputs in their order, and give a room its inputs one after the other.
//! - **Join in this order:** [`Input::Reserve`]; then check what the person may see, even if that was
//!   checked before; then ask the log ([`LogView::catch_up`]) and send what is missing straight from
//!   the table; then [`Input::Enter`]. In any other order a change of access can get lost.
//! - **Every [`Input::Reserve`] is owed an [`Input::Leave`]**, also when the check fails, the log cannot be
//!   read, or the browser is gone before it enters. Until then the client id belongs to that socket, and
//!   the room stays open. Only after an [`Output::Close`] it is not needed, and does no harm.
//! - **Say a level again after [`Input::Enter`] if it went up since the check began.** While somebody
//!   joins, [`Input::Level`] only takes away.
//! - [`Output::Ready`] says that [`SaveSlot::freeze`] has a batch. Whoever takes one always sends back
//!   how it ended, with [`Batch::ended`] and [`Input::Saved`], or the page is not saved until the
//!   batch counts as lost ([`Output::SaveLost`]). When nobody knows whether it was stored, that is
//!   [`SaveResult::Unclear`], and never a guess.
//! - **Write [`Batch::notes`] only if the rows of the batch are new**, in the same transaction. If they
//!   are in the log already, the batch comes a second time, and its notes may have changed since.
//! - Answer [`Output::Reload`], [`Output::StartOver`] and [`Output::Settle`], however long it takes. The room waits, and
//!   until then everybody sees that their edits are not saved.
//! - Count what [`Output::Strike`], [`Output::NewClient`], [`Output::PutBack`] and
//!   [`Output::Repeated`] say against the account, and send [`Input::Allow`] to all its rooms when a budget
//!   is used up, and when it is not any more.
//! - **Limit the memory of all rooms together.** A room limits what waits because of each account on its
//!   page, and knows nothing of others. [`Room::held`] says what it has, and [`SaveSlot::unsaved`] what of
//!   it goes away with the next saves.
//! - Stop reading from the sockets of an account at [`Output::StopReading`]. Closing them instead would
//!   throw people out during every longer outage.
//! - Move the whole room to another thread for an input that [`Room::is_costly`].

mod batch;
mod catch_up;
mod close;
mod document;
pub mod frames;
mod note;
mod plans;
mod policy;
mod position;
mod put_back;
mod rescued;
mod room;
mod slot;
mod update;

pub use batch::{
    Batch, BatchOutcome, BodyId, Brings, ClientRow, EditMakes, EditName, EditTicket, LoggedEdit,
    PeerId, Receipt, Row, SaveResult, ThreadMark, Through, Unsaved,
};
pub use catch_up::{CatchUp, History, LogView};
pub use close::{AfterClose, CloseReason};
pub use document::StoredBody;
pub use note::{Note, NoteChange, NoteKey};
pub use plans::{Planned, check_blocks};
pub use policy::Policy;
pub use position::{Generation, LogEntry, LogSeq, Position, WriterEpoch};
pub use room::{
    Allowance, EditRefused, Entering, FreshDocumentError, Have, Input, OpenBody, Output, Plan,
    QuoteRefused, ReloadReason, Reserve, Room, Settings, SettleNews, SettleWish, SettledSoFar,
    SnapshotNews, StartOverReason, StartOverResult, fresh_document,
};
pub use slot::SaveSlot;
pub use update::{Difference, OriginalUpdate, StateVector, StoredUpdate};
