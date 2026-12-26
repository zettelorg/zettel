//! Finds pages by what a person types.
//!
//! The browser runs this as WebAssembly (`zettel-find-wasm`), so that titles appear while somebody is
//! typing, without a request.

mod index;

pub use index::{TitleHit, TitleIndex, TitleRow};
