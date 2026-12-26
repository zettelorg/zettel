//! What waits to be written to one socket.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Bytes;
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::sync::CancellationToken;
use zettel_collab::CloseReason;

/// How much may wait for a client that does not read. A page is larger than most of that, and goes alone.
const MOST_FRAMES: usize = 256;
const MOST_BYTES: usize = 32 << 20;

/// What a room has for a socket, in this order.
#[derive(Debug)]
pub(super) enum Outgoing {
    Frame(Bytes),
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

pub(super) fn outbox() -> (Outbox, Mail, Signs) {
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
        let bytes = self.waiting.bytes.fetch_add(frame.len(), Ordering::Relaxed);
        let frames = self.waiting.frames.fetch_add(1, Ordering::Relaxed);
        // One frame alone may be of any size.
        let is_too_much = bytes > 0 && bytes + frame.len() > MOST_BYTES;
        if frames >= MOST_FRAMES || is_too_much {
            self.cut.cancel();
            return Err(TooSlow);
        }
        self.push(Outgoing::Frame(frame));
        self.waiting.queued.notify_one();
        Ok(())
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
    use super::*;

    async fn drain(mail: &mut Mail) -> Vec<Outgoing> {
        let mut all = Vec::new();
        while let Some(outgoing) = mail.next().await {
            all.push(outgoing);
        }
        all
    }

    #[tokio::test]
    async fn the_end_comes_after_everything_and_always_finds_room() {
        let (outbox, mut mail, signs) = outbox();
        for _ in 0..MOST_FRAMES {
            outbox.send(Bytes::from_static(b"a")).unwrap();
        }
        outbox.join_gap();
        outbox.close(CloseReason::Stopping);
        drop(outbox);
        assert!(!signs.cut.is_cancelled());
        let all = drain(&mut mail).await;
        assert_eq!(all.len(), MOST_FRAMES + 2);
        let last = all.last().unwrap();
        assert!(matches!(last, Outgoing::Close(CloseReason::Stopping)));
    }

    #[tokio::test]
    async fn whoever_does_not_read_is_cut_off() {
        let (outbox, mail, signs) = outbox();
        for _ in 0..MOST_FRAMES {
            outbox.send(Bytes::from_static(b"a")).unwrap();
        }
        assert_eq!(outbox.send(Bytes::from_static(b"a")), Err(TooSlow));
        signs.cut().await;
        drop(mail);

        let (outbox, mail, _signs) = super::outbox();
        let half = Bytes::from(vec![0; MOST_BYTES / 2]);
        for _ in 0..2 {
            outbox.send(half.clone()).unwrap();
        }
        // What was written makes room again.
        mail.written(half.len());
        outbox.send(half).unwrap();
        assert_eq!(outbox.send(Bytes::from_static(b"a")), Err(TooSlow));
    }

    #[test]
    fn one_frame_of_any_size_can_be_sent() {
        let (outbox, _mail, _signs) = outbox();
        let huge = Bytes::from(vec![0; MOST_BYTES + 1]);
        outbox.send(huge).unwrap();
    }
}
