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
    /// Bytes of the whole document as Yjs encodes it, held updates included. Nothing is added to a
    /// document of this size. Deleting stays possible, though it can add some bytes at first.
    pub document_bytes: usize,
    /// Levels of elements inside each other. An element at the top is at level one, and text does
    /// not count.
    pub nesting: usize,
    /// Updates that wait for others which have not arrived. The work for each grows with their
    /// number: 1,000 took 70 ms in total and 10,000 took 10 s.
    pub held_updates: usize,
    /// Bytes of the updates that wait.
    pub held_bytes: usize,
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
            nesting: 32,
            held_updates: 512,
            held_bytes: 4 * MIB,
            stored_bytes: 64 * MIB,
            stored_structs: 8_000_000,
        }
    }
}

/// The limits of one message on the socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLimits {
    /// Bytes of the update in a sync step 2 or an update message.
    pub update_bytes: usize,
    /// Bytes of the state vector in a sync step 1. Every client that ever edited a page takes
    /// about ten, so this is room for 100,000.
    pub state_vector_bytes: usize,
    /// Bytes of an awareness message.
    pub awareness_bytes: usize,
    /// Bytes of a message with a type this module does not know.
    pub other_bytes: usize,
}

impl Default for MessageLimits {
    fn default() -> Self {
        Self {
            update_bytes: 8 * MIB,
            state_vector_bytes: MIB,
            awareness_bytes: 16 << 10,
            other_bytes: 1 << 10,
        }
    }
}
