//! Which updates of one socket were taken, and which of them may be called saved.

use std::collections::VecDeque;

use super::log::Stored;
use crate::policy::Policy;
use crate::position::LogSeq;

/// Whether a socket's updates are taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Intake {
    Open,
    /// One was refused. None after it is taken either, whatever it is: "the first n are stored" would
    /// not be true any more.
    Refused,
    /// One came while the page was starting over. The browser does not know, so it has to join again.
    Missed,
}

/// The updates of one socket that brought nothing new. Each one that did makes up for one of them.
#[derive(Debug, Default)]
struct Repeated {
    updates: usize,
    bytes: usize,
}

/// The updates of one socket, which have the numbers 1, 2, 3 and so on.
#[derive(Debug)]
pub(crate) struct Receipts {
    intake: Intake,
    taken: u32,
    confirmed: u32,
    /// Update numbers, and the entry that has to be stored before they are.
    waiting: VecDeque<(u32, LogSeq)>,
    repeated: Repeated,
}

impl Receipts {
    pub(crate) fn new() -> Self {
        Self {
            intake: Intake::Open,
            taken: 0,
            confirmed: 0,
            waiting: VecDeque::new(),
            repeated: Repeated::default(),
        }
    }

    /// The number of the update that comes now, or `None` when no more are taken.
    pub(crate) fn next(&self) -> Option<u32> {
        match self.intake {
            Intake::Open => self.taken.checked_add(1),
            Intake::Refused | Intake::Missed => None,
        }
    }

    /// The next update is stored as soon as `needs` is. For one that brought nothing new that is
    /// everything the document held at that moment: what it repeats may itself be unsaved.
    pub(crate) fn take(&mut self, needs: LogSeq) {
        self.taken = self.taken.saturating_add(1);
        match self.waiting.back_mut() {
            Some((number, last)) if *last == needs => *number = self.taken,
            Some(_) | None => self.waiting.push_back((self.taken, needs)),
        }
    }

    /// Counts an update that brought nothing new. `false` when these are too many.
    pub(crate) fn repeat(&mut self, bytes: usize, policy: &Policy) -> bool {
        self.repeated.updates += 1;
        self.repeated.bytes += bytes;
        self.repeated.updates <= policy.repeated_updates
            && self.repeated.bytes <= policy.repeated_bytes
    }

    /// Counts one that did.
    pub(crate) fn make_up(&mut self, bytes: usize) {
        self.repeated.updates = self.repeated.updates.saturating_sub(1);
        self.repeated.bytes = self.repeated.bytes.saturating_sub(bytes);
    }

    /// Takes no update from now on.
    pub(crate) fn refuse(&mut self) {
        self.intake = Intake::Refused;
    }

    /// The same, for an update that nobody was told about.
    pub(crate) fn miss(&mut self) {
        if self.intake == Intake::Open {
            self.intake = Intake::Missed;
        }
    }

    /// Whether one was refused, and the browser was told.
    pub(crate) fn has_refused(&self) -> bool {
        self.intake == Intake::Refused
    }

    pub(crate) fn has_missed(&self) -> bool {
        self.intake == Intake::Missed
    }

    /// Counts what is stored now. Returns whether that is more than before.
    pub(crate) fn confirm(&mut self, stored: Stored) -> bool {
        let before = self.confirmed;
        while let Some((number, _)) = self
            .waiting
            .pop_front_if(|(_, needs)| stored.covers(*needs))
        {
            self.confirmed = number;
        }
        self.confirmed > before
    }

    /// The memory that it takes.
    pub(crate) fn held(&self) -> usize {
        self.waiting.capacity() * size_of::<(u32, LogSeq)>()
    }

    /// So many updates are stored, counted from the first.
    pub(crate) fn confirmed(&self) -> u32 {
        self.confirmed
    }

    /// The entry that has to be stored before all taken updates are.
    pub(crate) fn needs(&self) -> Option<LogSeq> {
        self.waiting.back().map(|(_, needs)| *needs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_confirmed_when_what_they_need_is_stored() {
        let mut receipts = Receipts::new();
        for needs in [5, 5, 7] {
            receipts.take(LogSeq::new(needs));
        }
        assert!(!receipts.confirm(Stored::for_test(4)));
        assert!(receipts.confirm(Stored::for_test(6)));
        assert_eq!(receipts.confirmed(), 2);
        assert_eq!(receipts.needs(), Some(LogSeq::new(7)));
        assert!(receipts.confirm(Stored::for_test(7)));
        assert_eq!(receipts.confirmed(), 3);
        assert_eq!(receipts.needs(), None);
    }

    #[test]
    fn nothing_is_taken_after_a_refusal() {
        let mut receipts = Receipts::new();
        assert_eq!(receipts.next(), Some(1));
        receipts.take(LogSeq::new(1));
        receipts.refuse();
        assert_eq!(receipts.next(), None);
        assert!(receipts.confirm(Stored::for_test(9)));
        assert_eq!(receipts.confirmed(), 1);
        receipts.miss();
        assert!(!receipts.has_missed());
    }
}
