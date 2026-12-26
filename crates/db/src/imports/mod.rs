//! Imports of pages from other programs.
//!
//! An import is stored with its archive and one item for each note before anything is made of it, and the
//! state of an item is written in the transaction that makes its page. So a server that stops in the middle
//! goes on where it was.
//!
//! Imports belong to people at a browser: no API token gets at them, so nothing here has to say what it does
//! to an [`Approver`](crate::approval::Approver).

mod commit;
mod items;
mod lifecycle;

pub use commit::{ImportedFile, ImportedPage, PageOutcome};
pub use items::{NewItem, NewItemState, PendingItem};
pub use lifecycle::{ChosenTag, ImportChoices, ImportJob, ImportStage, ImportUpload};
