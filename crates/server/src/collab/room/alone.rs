//! What a room hears next, while somebody has it for themselves and while nobody has.
//!
//! A change of the whole page is made for one version of it, and on a large page that takes longer than somebody who types
//! pauses. So after some tries in passing, whoever makes one has the room for themselves for a moment: what everybody else
//! sends waits in its queue, as it does while the room reads its document again, and comes right after the change.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use super::ToRoom;
use crate::collab::now;

/// So long everybody else waits at most because of one request, however often it tries. A browser says after two seconds that
/// something is not saved yet, and what is typed stays in it all that time.
const LONGEST: Duration = Duration::from_secs(5);

/// What is left of [`LONGEST`] for one request, on one page. It has the page to itself again and again, and the room counts
/// how long. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct TimeAlone(Arc<Mutex<Duration>>);

impl Default for TimeAlone {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(LONGEST)))
    }
}

impl TimeAlone {
    fn left(&self) -> MutexGuard<'_, Duration> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_over(&self) -> bool {
        self.left().is_zero()
    }
}

/// The queue of somebody who has the room for themselves. It is over when they drop their end, or when their
/// [time](TimeAlone) is.
#[derive(Debug)]
pub(in crate::collab) struct Alone {
    letters: mpsc::Receiver<ToRoom>,
    time: TimeAlone,
    began: Option<Instant>,
    /// `None` when the time is over: nothing more is taken, and what was taken is still done.
    until: Option<Instant>,
}

impl Alone {
    /// With the end that they send to. The time begins when the room takes it.
    pub(in crate::collab) fn new(time: TimeAlone) -> (mpsc::Sender<ToRoom>, Self) {
        let (sender, letters) = mpsc::channel(1);
        let alone = Self {
            letters,
            time,
            began: None,
            until: None,
        };
        (sender, alone)
    }

    /// The time begins.
    pub(super) fn begins(mut self) -> Self {
        let now = now();
        self.began = Some(now);
        self.until = Some(now + *self.time.left());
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

impl Drop for Alone {
    fn drop(&mut self) {
        if let Some(began) = self.began {
            let mut left = self.time.left();
            *left = left.saturating_sub(now().saturating_duration_since(began));
        }
    }
}

/// What a room hears.
#[derive(Debug)]
pub(in crate::collab) struct Letters {
    /// Questions about the document that change nothing, from work that has memory in hand. They wait for nobody who has
    /// the room for themselves.
    pub(in crate::collab) questions: mpsc::Receiver<ToRoom>,
    pub(in crate::collab) everybody: mpsc::Receiver<ToRoom>,
}

/// The next letter: a question, or one from whoever has the room for themselves, or else from everybody. Nothing is lost if
/// nobody waits for it to the end.
pub(super) async fn next(letters: &mut Letters, alone: &mut Option<Alone>) -> Option<ToRoom> {
    let Letters {
        questions,
        everybody,
    } = letters;
    tokio::select! {
        biased;
        Some(question) = questions.recv() => Some(question),
        letter = next_change(everybody, alone) => letter,
    }
}

async fn next_change(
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
