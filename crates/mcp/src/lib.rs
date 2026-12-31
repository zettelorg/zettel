//! The MCP endpoint: an AI client calls the routes of the API as tools.
//!
//! The tools are those of `zettel-tools`, which knows what each route takes and calls it with the caller's own
//! token. Here is how the protocol shows them. This crate gets a router and the document that describes it, and
//! knows neither the database nor a single handler.
//!
//! **It decides about no permission.** Which tools a client sees, and in which words, is decided here. Whether
//! a call is allowed is decided where it is for everybody else, by the route.
//!
//! - A list has the usual tools with all that it takes to use them (`whole.rs`), and the others in short (`short.rs`), so
//!   that it does not grow with every route as long as its description.
//! - What a list lacks is found and run by other tools (`finder.rs`), which take the same arguments as the tool itself.
//! - An answer can have many megabytes. It is written into what the protocol puts around it while it is sent
//!   (`envelope.rs`).

mod definition;
mod envelope;
mod finder;
mod icon;
mod instructions;
mod options;
mod serve;
mod short;
#[cfg(test)]
mod testing;
mod turned_away;
mod whole;

pub use options::{BadOption, Options, Shown};
pub use serve::service;
pub use turned_away::{TurnedAway, Wanted};
