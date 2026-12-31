//! What a room hears next, while somebody has it for themselves and while nobody has.
//!
//! A change of the whole page is made for one version of it, and on a large page that takes longer than somebody who types
//! pauses. So after some tries in passing, whoever makes one has the room for themselves for a moment: what everybody else
//! sends waits in its queue, as it does while the room reads its document again, and comes right after the change.

use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use super::ToRoom;
use crate::collab::now;

/// So long everybody else waits at most. A browser says after two seconds that something is not saved yet, and what is
/// typed stays in it all that time.
const LONGEST: Duration = Duration::from_secs(5);

/// The queue of somebody who has the room for themselves. It is over when they drop their end, or after [`LONGEST`].
#[derive(Debug)]
pub(in crate::collab) struct Alone {
    letters: mpsc::Receiver<ToRoom>,
    /// `None` when the time is over: nothing more is taken, and what was taken is still done.
    until: Option<Instant>,
}

impl Alone {
    /// With the end that they send to. The time begins when the room takes it.
    pub(in crate::collab) fn new() -> (mpsc::Sender<ToRoom>, Self) {
        let (sender, letters) = mpsc::channel(1);
        let alone = Self {
            letters,
            until: None,
        };
        (sender, alone)
    }

    /// The time begins.
    pub(super) fn begins(mut self) -> Self {
        self.until = Some(now() + LONGEST);
        self
    }

    /// When the time is over, if it is not yet. Ask again after that.
    pub(super) fn ends(&mut self) -> Option<Instant> {
        if self.until.is_some_and(|until| until <= now()) {
            self.until = None;
            self.letters.close();
        }
        self.until
    }
}

/// The next letter: from whoever has the room for themselves, or else from `everybody`. Nothing is lost if nobody waits
/// for it to the end.
pub(super) async fn next(
    everybody: &mut mpsc::Receiver<ToRoom>,
    alone: &mut Option<Alone>,
) -> Option<ToRoom> {
    if let Some(first) = alone {
        if let Some(letter) = first.letters.recv().await {
            return Some(letter);
        }
        *alone = None;
    }
    everybody.recv().await
}
