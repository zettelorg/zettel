//! The MCP endpoint: an AI client calls the routes of the API as tools.
//!
//! This crate gets a router and the document that describes it, and knows nothing else: neither the
//! database nor a single handler. A tool is made of what the document says about a route, so a new route is
//! a tool without anybody writing one, and a call is a request that goes through the whole router with the
//! caller's own token.
//!
//! **It decides about no permission.** Which tools a client sees, and in which words, is decided here. Whether
//! a call is allowed is decided where it is for everybody else, by the route.
//!
//! What it adds is for the case that the caller is a model which has just read what a stranger wrote:
//!
//! - what shares or deletes for good is reached only by its own name (`tools.rs`, `finder.rs`),
//! - agreeing that other people can read a page is a tool of its own (`consent.rs`),
//! - whatever writes says who reads the place, and that has to be true (`destination.rs`),
//! - characters that show nothing are shown (`text.rs`).

mod api;
mod caller;
mod consent;
mod destination;
mod failure;
mod finder;
mod input;
mod instructions;
mod options;
mod serve;
#[cfg(test)]
mod testing;
mod text;
mod tools;

pub use caller::{Caller, Place, Places};
pub use input::Fault;
pub use options::{BadOption, Options, Shown};
pub use serve::service;
pub use tools::NotATool;
