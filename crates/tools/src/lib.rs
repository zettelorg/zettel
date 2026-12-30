//! The routes of the API as tools for a model.
//!
//! This crate gets a router and the document that describes it, and knows nothing else: neither the
//! database nor a single handler. A tool is made of what the document says about a route, so a new route is
//! a tool without anybody writing one, and a call is a request that goes through the whole router with the
//! caller's own credentials.
//!
//! **It decides about no permission.** Whether a call is allowed is decided where it is for everybody else, by
//! the route.
//!
//! What it adds is for the case that the caller is a model which has just read what a stranger wrote:
//!
//! - what shares or deletes for good is marked as something that only a call by its own name may reach
//!   ([`Reached`]),
//! - agreeing that other people can read a page is a tool of its own (`consent.rs`),
//! - whatever changes something says what it does, and that has to be true ([`Approval`]),
//! - nothing goes into a call that its definition does not know, and nothing that is endless (`check.rs`),
//! - characters that show nothing are shown (`text.rs`),
//! - a file is written as base64, a search says less about each page, and the tree is one text (`file.rs`, `hits.rs`,
//!   `tree.rs`).
//!
//! An answer can have many megabytes. It is passed on as the bytes that the route has sent ([`Reply`]), and
//! nothing is made of them but the piece that goes out next (`written.rs`).
//!
//! How a model gets to know of the tools is not decided here: the MCP endpoint is one way (`zettel-mcp`).

mod api;
mod approval;
mod brief;
mod caller;
mod check;
mod consent;
mod destination;
mod excerpt;
mod failure;
mod file;
mod hits;
mod input;
mod reply;
#[cfg(test)]
mod testing;
mod text;
mod tools;
mod tree;
pub mod words;
mod written;

pub use api::Api;
pub use approval::Approval;
pub use caller::Caller;
pub use failure::{Failure, ToolProblem};
pub use file::MOST_CHARS_OF_A_FILE;
pub use input::Fault;
pub use reply::Reply;
pub use text::capped;
pub use tools::{NotATool, Reached, Tool, Tools};
pub use written::{Length, as_text};

/// The arguments of a call, or the schema of them.
pub type JsonObject = serde_json::Map<String, serde_json::Value>;
