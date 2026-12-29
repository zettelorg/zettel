//! What time it is, for the ids that have to be in an order.

use std::time::SystemTime;

/// The clock of the server. It can be set back, and after a restart it can be behind what is stored, so
/// nothing here takes an order from it alone: whoever makes an id that has to come after another reads that
/// one first. A test has a clock that is wrong.
#[derive(Debug, Clone, Copy)]
pub struct Clock(fn() -> SystemTime);

impl Clock {
    /// A clock that says what `now` says.
    #[must_use]
    pub const fn new(now: fn() -> SystemTime) -> Self {
        Self(now)
    }

    pub(crate) fn now(self) -> SystemTime {
        (self.0)()
    }
}

impl Default for Clock {
    /// The clock of the machine.
    fn default() -> Self {
        Self(SystemTime::now)
    }
}
