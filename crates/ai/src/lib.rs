//! Talks to providers of language models. It knows nothing of pages, people or the database.
//!
//! So far it can make a client for the Claude API, and nothing in the server uses it.

pub mod claude;
