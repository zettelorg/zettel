//! What a document and a message may cost.

const MIB: usize = 1 << 20;

/// The limits of one document. [`Limits::default`] holds the values the server runs with; tests
/// use smaller ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Bytes in one update from a peer.
    pub update_bytes: usize,
    /// Structs in one update from a peer, and also the deleted ranges in it. A page of 6.4 MB
    /// already holds 295,801 structs, and a client that was offline sends all of it at once, so
    /// 200,000 is too few.
    pub update_structs: usize,
    /// Bytes of the whole document as Yjs encodes it. Nothing is added to a
    /// document of this size. Deleting stays possible, though it can add some bytes at first.
    pub document_bytes: usize,
    /// Elements and texts right in the document, which are the blocks of a page. A document can have more, from
    /// when there was no such limit, or because the server puts text back: then nobody adds to them.
    pub document_children: usize,
    /// Clients that have ever written in the document. Every time somebody opens a page and edits
    /// it, there is one more, and none ever goes. The state vector has an entry of at most 16 bytes
    /// for each and has to stay under 1 MiB, or nobody can join any more. Loading a document with
    /// more of them is always possible.
    pub clients: usize,
    /// Levels of elements inside each other. An element at the top is at level one, and text does
    /// not count.
    pub nesting: usize,
    /// Bytes of one stored snapshot or log entry. Larger than the limits for peers on purpose, so
    /// that lowering one of those never locks a stored page.
    pub stored_bytes: usize,
    /// Structs in one stored snapshot or log entry.
    pub stored_structs: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            update_bytes: 8 * MIB,
            update_structs: 1_000_000,
            document_bytes: 16 * MIB,
            document_children: 20_000,
            clients: 65_000,
            nesting: 32,
            stored_bytes: 64 * MIB,
            stored_structs: 8_000_000,
        }
    }
}

/// The limits of one message on the socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLimits {
    /// Bytes of an update.
    pub update_bytes: usize,
    /// Bytes of an awareness message.
    pub awareness_bytes: usize,
    /// Bytes of a message with a type this module does not know. The largest of ours is the one
    /// that joins a page, which has a state vector in it.
    pub other_bytes: usize,
}

impl Default for MessageLimits {
    fn default() -> Self {
        Self {
            update_bytes: 8 * MIB,
            awareness_bytes: 16 << 10,
            other_bytes: MIB + (1 << 10),
        }
    }
}
