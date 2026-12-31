//! The numbers a room runs with.

use std::time::Duration;

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// Every threshold and every delay of a room. [`Policy::default`] is what the server uses; tests use
/// smaller ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    /// Bytes of one account that may wait to be saved on one page, with what they take in memory. One
    /// update alone may be larger. Nobody else is closed because of them.
    pub share_bytes: usize,
    /// From here on nothing more is read from the sockets of that account until half of it is saved. So
    /// a flood is slowed down where it comes from, and what others type is in the next save or the one
    /// after that.
    pub share_rows_read: usize,
    pub share_bytes_read: usize,
    /// How many texts may wait to be put back, or be put back at once, that were lost with updates of
    /// one account. They take up to `share_bytes` as well.
    pub most_lost_texts: usize,
    /// What the updates of one account may make the server read again and again: whole pages, or the
    /// text of notes. So much is free at once, for somebody who has worked offline on a large page, and that
    /// much more in each `work_time`.
    pub work_bytes: usize,
    pub work_time: Duration,
    /// Bytes and entries of one save. A group is never cut, so one alone may be larger.
    pub batch_bytes: usize,
    pub batch_rows: usize,
    /// Stored entries that are kept for somebody who is just catching up.
    pub tail_bytes: usize,
    pub tail_rows: usize,
    /// How often somebody who catches up may fall behind the tail.
    pub join_gaps: u8,
    /// When people are told that their edits wait.
    pub storage_late: Duration,
    /// Updates that bring nothing new which one socket may send, by number and by bytes. They are not
    /// stored, so nothing else bounds them. An honest browser repeats what was not confirmed, once.
    pub repeated_updates: usize,
    pub repeated_bytes: usize,
    /// How long a save may take before its batch counts as lost and goes again. Longer than the saver
    /// itself waits for the database.
    pub save_lost: Duration,
    /// Text that was put back is remembered, in case that its author had deleted it. The oldest is
    /// forgotten past this many bytes of memory.
    pub put_back_bytes: usize,
    /// Bytes of a cursor. The editor's has some 150, and everybody gets each.
    pub cursor_bytes: usize,
    /// Between two messages with cursors.
    pub presence_every: Duration,
    /// A socket that got nothing for this long gets an empty Log.
    pub silence: Duration,
    /// How long an open page has to put back its own text.
    pub rescue: Duration,
    /// A room that nobody is in closes after this.
    pub empty: Duration,
    /// Settling starts this long after the last save, and while saves go on, this often. In a room that nobody is in it
    /// starts at once.
    pub settle_after: Duration,
    pub settle_every: Duration,
    /// A job to settle that nobody hears of again counts as failed after this.
    pub settle_lost: Duration,
    /// Settling that failed is tried again after this.
    pub settle_retry: Duration,
    /// A snapshot is due past this much log, or half the size of the snapshot before it.
    pub snapshot_log_bytes: usize,
    pub snapshot_log_rows: usize,
    pub revision_every: Duration,
    /// From this many client ids on, the page starts over when nobody is there.
    pub many_clients: usize,
    /// From here on it does not wait for that. Below the number at which the engine refuses new
    /// ones, see [`Limits::clients`](zettel_doc::engine::Limits::clients).
    pub too_many_clients: usize,
    /// The same, for a page that can have no snapshot.
    pub long_log_bytes: usize,
    /// With people there, a page starts over after this long without an edit,
    pub start_over_quiet: Duration,
    /// or when it has waited this long.
    pub start_over_latest: Duration,
    /// Updates that are on their way when a page starts over are still taken for this long.
    pub start_over_grace: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            share_bytes: 8 * MIB,
            share_rows_read: 500,
            share_bytes_read: MIB,
            most_lost_texts: 1_000,
            work_bytes: 256 * MIB,
            work_time: Duration::from_mins(4),
            batch_bytes: MIB,
            batch_rows: 1_000,
            tail_bytes: MIB,
            tail_rows: 512,
            join_gaps: 5,
            storage_late: Duration::from_secs(2),
            repeated_updates: 1_000,
            repeated_bytes: 16 * MIB,
            save_lost: Duration::from_secs(30),
            put_back_bytes: MIB,
            cursor_bytes: KIB,
            presence_every: Duration::from_millis(100),
            silence: Duration::from_secs(20),
            rescue: Duration::from_secs(10),
            empty: Duration::from_mins(1),
            settle_after: Duration::from_secs(1),
            settle_every: Duration::from_secs(10),
            settle_lost: Duration::from_mins(5),
            settle_retry: Duration::from_secs(10),
            snapshot_log_bytes: 64 * KIB,
            snapshot_log_rows: 2_000,
            revision_every: Duration::from_mins(10),
            many_clients: 50_000,
            too_many_clients: 60_000,
            long_log_bytes: 16 * MIB,
            start_over_quiet: Duration::from_secs(2),
            start_over_latest: Duration::from_mins(10),
            start_over_grace: Duration::from_secs(1),
        }
    }
}
