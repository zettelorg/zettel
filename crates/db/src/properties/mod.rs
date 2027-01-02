//! Properties, and what pages have of them.
//!
//! A property belongs to the workspace or to one database, and a page has at most one value of each. Whoever
//! can read a page that has a value of a property knows that property. A member who is no guest knows those
//! of the workspace besides, and whoever can read a database knows its columns: `known.rs` is the one place that says so.
//!
//! Tags are the options of one property of the workspace. `crate::tags` puts them on pages by its own rules, and a value of
//! that property is written here like any other, with a tag in the place of an option.
//!
//! A property that was deleted keeps its values for 30 days. Every statement here leaves it out, and `cleanup.rs` takes it
//! away when they are over. An option that was deleted is in a table of its own meanwhile, with the pages that had it.

mod cell;
mod change;
mod known;
mod manage;
mod named;
mod options;
mod read;
mod store;
mod visited;

pub(crate) use cell::Cell;
pub(crate) use change::{PageChange, SaidIn, change_values};
pub(crate) use known::{
    Here, KnownProperties, databases_showing, fold, fold_names, kind_of, knows_all, lists_showing,
    stored_kind,
};
pub(crate) use manage::{
    MOST as MOST_PROPERTIES, columns_are_told_apart, deleted_of, insert_property,
};
pub(crate) use named::option_called;
pub use options::MOST as MOST_OPTIONS;
pub(crate) use read::Values;
pub(crate) use store::{FirstValue, insert_first};
pub(crate) use visited::VisitedValues;
