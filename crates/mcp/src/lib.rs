//! The MCP endpoint: an AI client calls the routes of the API as tools.
//!
//! The tools are those of `zettel-tools`, which knows what each route takes and calls it with the caller's own
//! token. Here is how the protocol shows them. This crate gets a router and the document that describes it, and
//! knows neither the database nor a single handler.
//!
//! **It decides about no permission.** Which tools a client sees, and in which words, is decided here. Whether
//! a call is allowed is decided where it is for everybody else, by the route.
//!
//! - A list has the usual tools with all that can be said about them, and the others in short (`short.rs`), so
//!   that it does not grow with every route as long as its description.
//! - What shares or deletes for good is reached only by its own name (`definition.rs`, `finder.rs`), and so is
//!   whatever else a list has under its own name: a tool that runs others runs what the list lacks.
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

pub use options::{BadOption, Options, Shown};
pub use serve::service;
