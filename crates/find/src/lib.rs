//! Finds pages by what a person types.
//!
//! The browser runs this as WebAssembly (`zettel-find-wasm`), so that titles appear while somebody is
//! typing, without a request.

pub mod constants;
mod index;
mod quality;
mod share;

pub use index::{TitleHit, TitleIndex, TitleRow};
pub use quality::quality;
pub use share::Share;
