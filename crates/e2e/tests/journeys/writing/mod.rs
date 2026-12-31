//! People who change one thing after the other while something happens to the server.

mod assistant;
mod book;
mod by_assistant;
mod picture;
mod rules;
mod writer;

pub(crate) use writer::{Fate, WORDS, Writer, everybody_writes};
