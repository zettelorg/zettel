//! The document model: the schema of a page, the engine that edits it, its
//! block JSON, and the text extracted from it for search.
//!
//! This crate is pure. It does no I/O (no files, sockets, database or clock)
//! and has no `async` code: callers pass bytes and values in and get values
//! back. That keeps the document rules testable without a server or a
//! database, and lets the caller decide which thread CPU-heavy work runs on.
//!
//! It is empty so far.
