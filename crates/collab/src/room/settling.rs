//! When the background work on a page is due: the projection, the snapshot and the revision.

use std::time::{Duration, Instant};

use crate::policy::Policy;
use crate::position::LogSeq;

/// Work to do from the stored body, not from the room's document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleWish {
    /// What is stored at this moment. The projection goes at least this far.
    pub through: LogSeq,
    pub snapshot: bool,
    pub revision: bool,
}

/// How that work ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleNews {
    /// The projection is stored, and a revision if one was wished for.
    Done(SnapshotNews),
    Failed,
    /// The room's document is not what its log says.
    Diverged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotNews {
    /// None was wished for, or somebody else had stored one.
    None,
    /// It holds everything up to `through` of the wish.
    Stored { bytes: usize },
    /// The document cannot be written down in one piece, see
    /// [`SnapshotError`](zettel_doc::engine::SnapshotError).
    Refused,
}

/// What had been done when the page was loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettledSoFar {
    pub projected: LogSeq,
    /// The newest revision, and how old it is.
    pub revised: Option<(LogSeq, Duration)>,
}

#[derive(Debug, Clone, Copy, Default)]
struct LogSize {
    bytes: usize,
    rows: usize,
}

/// How often no snapshot could be made. The second time, the page needs a new document.
#[derive(Debug, Clone, Copy)]
enum Snapshots {
    Fine,
    /// The next try is due when the log has this many bytes.
    RefusedOnce {
        next_at: usize,
    },
    Refused,
}

/// A job that somebody else does.
#[derive(Debug)]
struct Running {
    wish: SettleWish,
    /// The size of the log when it was sent.
    log: LogSize,
    since: Instant,
}

/// Why nothing begins yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    No,
    /// Whoever the page was opened for has no place in it until then. That is not an empty room.
    Opened {
        until: Instant,
    },
    /// The last job came to nothing.
    Failed {
        until: Instant,
    },
}

impl Hold {
    fn until(self) -> Option<Instant> {
        match self {
            Self::No => None,
            Self::Opened { until } | Self::Failed { until } => Some(until),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Settling {
    stored: LogSeq,
    saved_at: Option<Instant>,
    /// When the first entry was saved that nothing was settled for since.
    behind_since: Option<Instant>,
    projected: LogSeq,
    revised: LogSeq,
    revised_at: Option<Instant>,
    /// After the snapshot.
    log: LogSize,
    snapshot_bytes: usize,
    snapshots: Snapshots,
    running: Option<Running>,
    hold: Hold,
}

impl Settling {
    pub(crate) fn new(
        stored: LogSeq,
        so_far: SettledSoFar,
        snapshot_bytes: usize,
        log: impl Iterator<Item = usize>,
        (now, policy): (Instant, &Policy),
    ) -> Self {
        let mut size = LogSize::default();
        for bytes in log {
            size.rows += 1;
            size.bytes += bytes;
        }
        let revised_at = so_far.revised.and_then(|(_, age)| now.checked_sub(age));
        Self {
            stored,
            saved_at: None,
            behind_since: None,
            projected: so_far.projected,
            revised: so_far.revised.map_or(LogSeq::START, |(seq, _)| seq),
            revised_at,
            log: size,
            snapshot_bytes,
            snapshots: Snapshots::Fine,
            running: None,
            hold: Hold::Opened {
                until: now + policy.settle_after,
            },
        }
    }

    /// An edit of the server is stored, and nobody is in the room. So the page was opened for that, and whoever has
    /// asked for the edit may look for its text at once.
    pub(crate) fn is_opened_for_an_edit(&mut self) {
        match self.hold {
            Hold::Opened { .. } => self.hold = Hold::No,
            Hold::No | Hold::Failed { .. } => {}
        }
    }

    pub(crate) fn saved(&mut self, bytes: usize, through: LogSeq, now: Instant) {
        self.stored = through;
        self.saved_at = Some(now);
        self.behind_since.get_or_insert(now);
        self.log.bytes += bytes;
        self.log.rows += 1;
    }

    pub(crate) fn log_bytes(&self) -> usize {
        self.log.bytes
    }

    pub(crate) fn can_have_no_snapshot(&self) -> bool {
        matches!(self.snapshots, Snapshots::Refused)
    }

    fn wants_snapshot(&self, is_empty: bool, policy: &Policy) -> bool {
        let LogSize { bytes, rows } = self.log;
        let limit = policy.snapshot_log_bytes.max(self.snapshot_bytes / 2);
        match self.snapshots {
            Snapshots::Fine if is_empty => rows > 0,
            Snapshots::Fine => bytes > limit || rows > policy.snapshot_log_rows,
            Snapshots::RefusedOnce { next_at } => bytes >= next_at,
            Snapshots::Refused => false,
        }
    }

    fn wants_revision(&self, is_empty: bool, now: Instant, policy: &Policy) -> bool {
        let is_old = |at| now.duration_since(at) >= policy.revision_every;
        self.stored > self.revised && (is_empty || self.revised_at.is_none_or(is_old))
    }

    /// Nothing is left to do for a room that nobody is in.
    pub(crate) fn is_done(&self, policy: &Policy) -> bool {
        self.running.is_none() && !self.has_work(true, policy)
    }

    fn has_work(&self, is_empty: bool, policy: &Policy) -> bool {
        self.stored > self.projected
            || self.wants_snapshot(is_empty, policy)
            || (is_empty && self.stored > self.revised)
    }

    pub(crate) fn deadline(
        &self,
        is_empty: bool,
        now: Instant,
        policy: &Policy,
    ) -> Option<Instant> {
        if let Some(running) = &self.running {
            return Some(running.since + policy.settle_lost);
        }
        if !self.has_work(is_empty, policy) {
            return None;
        }
        let quiet = self.saved_at.map(|at| at + policy.settle_after);
        let latest = self.behind_since.map(|at| at + policy.settle_every);
        let due = match (quiet, latest) {
            _ if is_empty => now,
            (Some(quiet), Some(latest)) => quiet.min(latest),
            (Some(due), None) | (None, Some(due)) => due,
            (None, None) => now,
        };
        Some(self.hold.until().map_or(due, |until| due.max(until)))
    }

    pub(crate) fn wish(
        &mut self,
        is_empty: bool,
        now: Instant,
        policy: &Policy,
    ) -> Option<SettleWish> {
        self.deadline(is_empty, now, policy)
            .filter(|due| *due <= now)?;
        if let Some(running) = &self.running {
            // Nobody has said how it ended.
            self.ended(running.wish, SettleNews::Failed, now, policy);
            return None;
        }
        let wish = SettleWish {
            through: self.stored,
            snapshot: self.wants_snapshot(is_empty, policy),
            revision: self.wants_revision(is_empty, now, policy),
        };
        self.running = Some(Running {
            wish,
            log: self.log,
            since: now,
        });
        self.behind_since = None;
        Some(wish)
    }

    pub(crate) fn ended(
        &mut self,
        about: SettleWish,
        news: SettleNews,
        now: Instant,
        policy: &Policy,
    ) {
        // One that was given up can still end, while the next is under way.
        let is_ours = |running: &mut Running| running.wish == about;
        let Some(Running { wish, log, .. }) = self.running.take_if(is_ours) else {
            return;
        };
        let SettleNews::Done(snapshot) = news else {
            self.hold = Hold::Failed {
                until: now + policy.settle_retry,
            };
            return;
        };
        self.hold = Hold::No;
        self.projected = wish.through;
        if wish.revision {
            self.revised = wish.through;
            self.revised_at = Some(now);
        }
        match snapshot {
            // Whoever stored one will be found out about when the page is loaded again.
            SnapshotNews::None if wish.snapshot => {
                self.hold = Hold::Failed {
                    until: now + policy.settle_retry,
                };
            }
            SnapshotNews::None => {}
            SnapshotNews::Stored { bytes } => {
                self.snapshots = Snapshots::Fine;
                self.snapshot_bytes = bytes;
                self.log.bytes -= log.bytes;
                self.log.rows -= log.rows;
            }
            SnapshotNews::Refused => self.snapshot_refused(policy),
        }
    }

    fn snapshot_refused(&mut self, policy: &Policy) {
        self.snapshots = match self.snapshots {
            Snapshots::Fine => Snapshots::RefusedOnce {
                next_at: self.log.bytes + policy.snapshot_log_bytes,
            },
            Snapshots::RefusedOnce { .. } | Snapshots::Refused => Snapshots::Refused,
        };
    }
}
