//! The files of pages. A row in `files` belongs to one page, and several of them may share the bytes, inside
//! one workspace only.
//!
//! The bytes are written and read in chunks, each by a statement of its own. Nothing holds a transaction or
//! a connection from one chunk to the next, however slow the other end is.
//!
//! **Nobody learns that a workspace has the same bytes already.** They are stored once, but whoever sends
//! them again waits as long, needs as much room and gets the same answer as for bytes that nobody has.

mod attach;
mod incoming;
mod pg_chunks;
mod read;
mod store;
mod upload;

pub(crate) use pg_chunks::CHUNKS_AT_ONCE;

pub use incoming::{DEAD_AFTER, Incoming};
pub use read::FileOnPage;
pub use store::{BlobRef, BlobStore, ByteRange, CHUNK_BYTES, PutError, Sha256Hash, Stored};
pub use upload::Upload;
