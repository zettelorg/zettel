//! What waits to be written to one socket.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Bytes;
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::sync::CancellationToken;
use zettel_collab::CloseReason;

use super::budgets::Unread;
use super::ledger::Load;

/// How many frames may wait for a client that does not read. How many bytes, the budget of the account says.
const MOST_FRAMES: usize = 256;

/// What a room has for a socket, in this order.
#[derive(Debug)]
pub(super) enum Outgoing {
    /// It counts against the account until it is written.
    Frame(Bytes, Load),
    /// Entries are missing: read the log again, and enter again.
    JoinGap,
    Close(CloseReason),
}

/// The client reads too slowly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TooSlow;

#[derive(Debug, Default)]
struct Waiting {
    frames: AtomicUsize,
    bytes: AtomicUsize,
    /// The first frame of a room is here.
    queued: Notify,
}

/// The room's end. A room never waits for a socket.
#[derive(Debug)]
pub(super) struct Outbox {
    queue: mpsc::Sender<Outgoing>,
    waiting: Arc<Waiting>,
    /// Too much is waiting, so nobody has to wait until the client has read the rest.
    cut: CancellationToken,
    reading: watch::Sender<bool>,
    unread: Unread,
}

/// The socket's end.
#[derive(Debug)]
pub(super) struct Mail {
    queue: mpsc::Receiver<Outgoing>,
    waiting: Arc<Waiting>,
}

/// What else a socket hears of its room, beside the mail.
#[derive(Debug, Clone)]
pub(super) struct Signs {
    waiting: Arc<Waiting>,
    cut: CancellationToken,
    reading: watch::Receiver<bool>,
}

pub(super) fn outbox(unread: Unread) -> (Outbox, Mail, Signs) {
    // One more for `JoinGap`, and one for the end, which always find room.
    let (sender, receiver) = mpsc::channel(MOST_FRAMES + 2);
    let waiting = Arc::<Waiting>::default();
    let cut = CancellationToken::new();
    let (reading, is_reading) = watch::channel(true);
    let outbox = Outbox {
        queue: sender,
        waiting: Arc::clone(&waiting),
        cut: cut.clone(),
        reading,
        unread,
    };
    let mail = Mail {
        queue: receiver,
        waiting: Arc::clone(&waiting),
    };
    let signs = Signs {
        waiting,
        cut,
        reading: is_reading,
    };
    (outbox, mail, signs)
}

impl Outbox {
    /// Leaves a frame for the socket. If too much is waiting, the socket ends at once.
    pub(super) fn send(&self, frame: Bytes) -> Result<(), TooSlow> {
        let has_room = self.waiting.frames.load(Ordering::Relaxed) < MOST_FRAMES;
        let load = has_room.then(|| self.unread.take(frame.len())).flatten();
        let Some(load) = load else {
            self.cut.cancel();
            return Err(TooSlow);
        };
        self.waiting.bytes.fetch_add(frame.len(), Ordering::Relaxed);
        self.waiting.frames.fetch_add(1, Ordering::Relaxed);
        self.push(Outgoing::Frame(frame, load));
        self.waiting.queued.notify_one();
        Ok(())
    }

    /// The bytes that wait.
    pub(super) fn waiting(&self) -> usize {
        self.waiting.bytes.load(Ordering::Relaxed)
    }

    pub(super) fn join_gap(&self) {
        self.push(Outgoing::JoinGap);
    }

    /// The last thing that the socket hears, after everything before it.
    pub(super) fn close(&self, why: CloseReason) {
        self.push(Outgoing::Close(why));
    }

    fn push(&self, outgoing: Outgoing) {
        // There is room, so the socket is gone, or it was cut off. Both are heard of in another way.
        let _ = self.queue.try_send(outgoing);
    }

    /// Whether anything more is to be read from the client.
    pub(super) fn read(&self, is_reading: bool) {
        self.reading.send_replace(is_reading);
    }
}

impl Mail {
    /// `None` when the room is gone.
    pub(super) async fn next(&mut self) -> Option<Outgoing> {
        self.queue.recv().await
    }

    /// This frame is with the client, or on its way.
    pub(super) fn written(&self, bytes: usize) {
        self.waiting.bytes.fetch_sub(bytes, Ordering::Relaxed);
        self.waiting.frames.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Signs {
    /// Ready when too much was waiting.
    pub(super) async fn cut(&self) {
        self.cut.cancelled().await;
    }

    /// Ready when the room has left something since the last time.
    pub(super) async fn queued(&self) {
        self.waiting.queued.notified().await;
    }

    /// Waits until something may be read from the client.
    pub(super) async fn may_read(&mut self) {
        // An error means that the room is gone, which the mail says too.
        let _ = self.reading.wait_for(|is_reading| *is_reading).await;
    }

    #[cfg(test)]
    pub(super) fn is_reading(&self) -> bool {
        *self.reading.borrow()
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::UserId;

    use super::*;
    use crate::collab::budgets::Budgets;

    const HALF: Bytes = Bytes::from_static(&[0; 16 << 20]);

    #[tokio::test]
    async fn the_end_comes_after_everything_and_always_finds_room() {
        let budgets = Budgets::default();
        let (outbox, mut mail, signs) = outbox(budgets.unread(UserId::generate()));
        for _ in 0..MOST_FRAMES {
            outbox.send(Bytes::from_static(b"a")).unwrap();
        }
        outbox.join_gap();
        outbox.close(CloseReason::Stopping);
        drop(outbox);
        assert!(!signs.cut.is_cancelled());
        let mut all = Vec::new();
        while let Some(outgoing) = mail.next().await {
            all.push(outgoing);
        }
        assert_eq!(all.len(), MOST_FRAMES + 2);
        let last = all.last().unwrap();
        assert!(matches!(last, Outgoing::Close(CloseReason::Stopping)));
    }

    #[tokio::test]
    async fn whoever_does_not_read_is_cut_off() {
        let budgets = Budgets::default();
        let (outbox, _mail, signs) = outbox(budgets.unread(UserId::generate()));
        for _ in 0..MOST_FRAMES {
            outbox.send(Bytes::from_static(b"a")).unwrap();
        }
        assert_eq!(outbox.send(Bytes::from_static(b"a")), Err(TooSlow));
        signs.cut().await;
    }

    /// However many sockets it has. Otherwise 64 of them would hold 2 GiB.
    #[tokio::test]
    async fn what_waits_for_one_account_has_an_end_on_all_pages_together() {
        let budgets = Budgets::default();
        let ana = UserId::generate();
        let (here, mut mail, _signs) = outbox(budgets.unread(ana));
        let (there, _mail, signs) = outbox(budgets.unread(ana));
        here.send(HALF).unwrap();
        there.send(HALF).unwrap();
        assert_eq!((here.waiting(), there.waiting()), (HALF.len(), HALF.len()));
        // What was written makes room again.
        let written = mail.next().await;
        mail.written(HALF.len());
        drop(written);
        there.send(HALF).unwrap();
        assert_eq!(there.send(Bytes::from_static(b"a")), Err(TooSlow));
        signs.cut().await;
        let (of_ben, _mail, _signs) = outbox(budgets.unread(UserId::generate()));
        let huge = Bytes::from(vec![0; 3 * HALF.len()]);
        of_ben.send(huge).unwrap();
    }
}
