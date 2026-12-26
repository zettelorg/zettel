//! People who change one thing after the other while something happens to the server.

mod book;
mod by_assistant;
mod writer;

pub(crate) use writer::{Fate, Writer, everybody_writes};
