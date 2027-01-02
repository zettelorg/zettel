//! Databases: pages whose subpages are their rows, with the columns and views that everybody sees alike.
//!
//! That a page is a database is one row in `databases`. Whatever makes a page below it, moves one there or
//! brings one back makes a row, and knows nothing of it.
//!
//! A view names properties, options and people by their ids, and only properties that are columns. Whatever of that is gone is
//! left out when the view is read, so nobody has to go through the views when a column is deleted, and it is back when the
//! column is.

mod columns;
mod copy;
mod days;
mod inspect;
mod make;
mod read;
mod row_test;
mod setup;
mod things;
mod views;

pub(crate) use columns::{add_as_column, has_room_for};
pub(crate) use copy::copy_with_values;
#[cfg(test)]
pub(crate) use days::read_span;
pub use inspect::{DamagedDatabase, InspectedDatabases};
pub(crate) use make::{FIRST_VIEW, insert_view};
pub(crate) use read::Structure;
pub(crate) use row_test::{Operand, Subject, Test, Tests, Things, goes_together};
pub(crate) use setup::{Reading, Resolved, Resolver, Wide};
