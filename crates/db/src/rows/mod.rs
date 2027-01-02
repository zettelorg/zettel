//! The rows of a database, as one reader may see them: which of them, in what order, and a part at a time.
//!
//! A row is a page whose parent is a database, and nothing about it is stored a second time. Which rows a view has is found
//! in two steps. The first (`facts.rs`) reads of every row that the caller can open only what the filters, the sorts and the
//! groups are about: some bytes for each, in two or three statements that are the same for every view. What they say about
//! a row is decided here, in plain code (`judge.rs`, `order.rs`), and so the number of rows is known, and that of each
//! group. The second reads the pages and the values of those rows alone that are shown.
//!
//! It takes what the database has rows for, whatever part of the list is asked for: with 10,000 of them some hundredths of a
//! second. A statement that stops at the end of a part would have to be another one for each filter and each order.

mod facts;
mod judge;
mod list;
mod order;
mod save;
mod visited;
mod write;

pub use save::{RowsToSave, SavedRow};
pub use visited::VisitedRows;
