//! The files of pages. A row in `files` belongs to one page, and several of them may share the bytes, inside
//! one workspace only.
//!
//! The bytes are written and read in chunks, each by a statement of its own. Nothing holds a transaction or
//! a connection from one chunk to the next, however slow the other end is.

mod read;
mod store;
mod upload;

pub use read::FileOnPage;
pub use store::{BlobError, BlobRef, BlobStore, ByteRange, ByteStream, Sha256Hash, Stored};
pub use upload::Upload;
