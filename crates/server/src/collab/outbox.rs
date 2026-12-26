//! What waits to be written to one socket.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use axum::body::Bytes;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use zettel_collab::CloseReason;
use zettel_collab::frames::is_document;

use super::memory::{Ledger, Load, Owner, Payer, Purpose};

/// How many frames may wait for a client that does not read.
const MOST_FRAMES: usize = 256;
/// So much may wait for each socket of what everybody on the page gets, however much its account has. The memory for
/// that is there anyway.
const SHARED: usize = 1 << 20;
/// A frame that always finds room: what somebody types, and what says how the socket is doing.
const SMALL: usize = 4 << 10;

/// What a room has for a socket, in this order.
#[derive(Debug)]
pub(super) enum Outgoing {
    Frame(Bytes, Waits),
    /// Entries are missing: read the log again, and enter again.
    JoinGap,
    Close(CloseReason),
}

/// A document that somebody has not read yet. Many can get the same bytes, which count for the first of them until the
/// last one has read them.
#[derive(Debug, Default)]
pub(super) struct Unread {
    /// Where they are, and how many. Nothing else can be there for as long as the load is.
    at: (usize, usize),
    load: Weak<Load>,
}

impl Unread {
    fn load(&mut self, frame: &Bytes, claimed: Option<Load>) -> Option<Arc<Load>> {
        let at = (frame.as_ptr().addr(), frame.len());
        if let Some(load) = self.load.upgrade().filter(|_| self.at == at) {
            // What was claimed for one more is given back.
            return Some(load);
        }
        let mut load = claimed?;
        load.set(frame.len());
        let load = Arc::new(load);
        (self.at, self.load) = (at, Arc::downgrade(&load));
        Some(load)
    }
}

/// Counts a frame until it is written.
#[derive(Debug)]
pub(super) struct Waits {
    _load: Arc<Load>,
    shared: usize,
    waiting: Arc<Waiting>,
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.waiting
            .shared
            .fetch_sub(self.shared, Ordering::Relaxed);
        self.waiting.frames.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The client reads too slowly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TooSlow;

#[derive(Debug, Default)]
struct Waiting {
    frames: AtomicUsize,
    /// Bytes of frames that others get too.
    shared: AtomicUsize,
}

/// The room's end. A room never waits for a socket.
#[derive(Debug)]
pub(super) struct Outbox {
    queue: mpsc::Sender<Outgoing>,
    waiting: Arc<Waiting>,
    /// Too much is waiting, so nobody has to wait until the client has read the rest.
    cut: CancellationToken,
    reading: watch::Sender<bool>,
    ledger: Ledger,
    payer: Payer,
    /// Memory that was claimed for the document.
    room: Option<Load>,
}

/// The socket's end.
#[derive(Debug)]
pub(super) struct Mail {
    queue: mpsc::Receiver<Outgoing>,
}

/// What else a socket hears of its room, beside the mail.
#[derive(Debug, Clone)]
pub(super) struct Signs {
    cut: CancellationToken,
    reading: watch::Receiver<bool>,
}

/// What waits there counts for `payer`.
pub(super) fn outbox(ledger: Ledger, payer: Payer) -> (Outbox, Mail, Signs) {
    // One more for `JoinGap`, and one for the end, which always find room.
    let (sender, receiver) = mpsc::channel(MOST_FRAMES + 2);
    let cut = CancellationToken::new();
    let (reading, is_reading) = watch::channel(true);
    let outbox = Outbox {
        queue: sender,
        waiting: Arc::default(),
        cut: cut.clone(),
        reading,
        ledger,
        payer,
        room: None,
    };
    let mail = Mail { queue: receiver };
    let signs = Signs {
        cut,
        reading: is_reading,
    };
    (outbox, mail, signs)
}

impl Outbox {
    /// The document that comes has its memory already.
    pub(super) fn make_room(&mut self, room: Load) {
        self.room = Some(room);
    }

    /// Leaves a frame for this socket. If too much is waiting, the socket ends at once.
    pub(super) fn send(&mut self, frame: Bytes, unread: &mut Unread) -> Result<(), TooSlow> {
        let bytes = frame.len();
        let take = || self.ledger.take(self.payer, Purpose::Have, bytes).ok();
        let load = if is_document(&frame) {
            let claimed = self.room.take().or_else(take);
            unread.load(&frame, claimed)
        } else {
            take().map(Arc::new)
        };
        let is_small = bytes <= SMALL;
        let owners = || self.payer.owners(Purpose::Have);
        let load = load.or_else(|| is_small.then(|| Arc::new(self.ledger.weigh(owners(), bytes))));
        self.push_frame(frame, load, 0)
    }

    /// Leaves a frame that others on the page get too. The room counts it for everybody together.
    pub(super) fn share(&mut self, frame: Bytes) -> Result<(), TooSlow> {
        let bytes = frame.len();
        let waits = self.shared() + bytes;
        let owners = self.payer.account.map(Owner::Account);
        let owners: Vec<_> = owners.into_iter().collect();
        let has_room = waits <= SHARED || self.ledger.has_room(self.payer, Purpose::Have, bytes);
        let load = has_room.then(|| Arc::new(self.ledger.weigh(owners, bytes)));
        self.push_frame(frame, load, bytes)
    }

    fn push_frame(
        &self,
        frame: Bytes,
        load: Option<Arc<Load>>,
        shared: usize,
    ) -> Result<(), TooSlow> {
        let has_place = self.waiting.frames.load(Ordering::Relaxed) < MOST_FRAMES;
        let Some(load) = load.filter(|_| has_place) else {
            self.cut.cancel();
            return Err(TooSlow);
        };
        self.waiting.shared.fetch_add(shared, Ordering::Relaxed);
        self.waiting.frames.fetch_add(1, Ordering::Relaxed);
        let waits = Waits {
            _load: load,
            shared,
            waiting: Arc::clone(&self.waiting),
        };
        self.push(Outgoing::Frame(frame, waits));
        Ok(())
    }

    /// The bytes that wait, of what others get too.
    pub(super) fn shared(&self) -> usize {
        self.waiting.shared.load(Ordering::Relaxed)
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
}

impl Signs {
    /// Ready when too much was waiting.
    pub(super) async fn cut(&self) {
        self.cut.cancelled().await;
    }

    pub(super) fn cut_token(&self) -> &CancellationToken {
        &self.cut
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
    use zettel_api::{UserId, WorkspaceId};

    use super::*;

    const MIB: usize = 1 << 20;

    fn somebody() -> Payer {
        Payer {
            workspace: WorkspaceId::generate(),
            account: Some(UserId::generate()),
        }
    }

    fn frame(bytes: usize) -> Bytes {
        vec![0; bytes].into()
    }

    #[tokio::test]
    async fn the_end_comes_after_everything_and_always_finds_room() {
        let (mut outbox, mut mail, signs) = outbox(Ledger::new(MIB), somebody());
        for number in 0..MOST_FRAMES {
            if number % 2 == 0 {
                outbox.send(frame(1), &mut Unread::default()).unwrap();
            } else {
                outbox.share(frame(1)).unwrap();
            }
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
        let (mut outbox, mut mail, signs) = outbox(Ledger::new(MIB), somebody());
        for _ in 0..MOST_FRAMES {
            outbox.share(frame(1)).unwrap();
        }
        drop(mail.next().await);
        outbox.share(frame(1)).unwrap();
        assert_eq!(outbox.share(frame(1)), Err(TooSlow));
        signs.cut().await;
    }

    /// However many sockets it has. Otherwise 64 of them would fill the server.
    #[tokio::test]
    async fn what_waits_for_one_account_has_an_end_on_all_pages_together() {
        let ledger = Ledger::new(80 * MIB);
        let ana = somebody();
        let (mut here, mut mail, _signs) = outbox(ledger.clone(), ana);
        let (mut there, _other_mail, signs) = outbox(ledger.clone(), ana);
        here.send(frame(20 * MIB), &mut Unread::default()).unwrap();
        there.send(frame(8 * MIB), &mut Unread::default()).unwrap();
        // What was written makes room again.
        drop(mail.next().await);
        there.share(frame(40 * MIB)).unwrap();
        assert_eq!(
            there.send(frame(8 * MIB), &mut Unread::default()),
            Err(TooSlow)
        );
        signs.cut().await;
        let (mut of_ben, _mail, _signs) = outbox(ledger, somebody());
        of_ben
            .send(frame(16 * MIB), &mut Unread::default())
            .unwrap();
    }

    /// Somebody pastes a picture's worth of text on a page with many readers, while the server is full.
    #[tokio::test]
    async fn what_everybody_gets_is_no_reason_to_cut_somebody_off() {
        let ledger = Ledger::new(MIB);
        let _full = ledger.weigh(vec![Owner::All], MIB);
        let (mut outbox, mut mail, signs) = outbox(ledger, somebody());
        outbox.share(frame(MIB)).unwrap();
        assert_eq!(outbox.shared(), MIB);
        drop(mail.next().await);
        assert_eq!(outbox.shared(), 0);
        outbox.share(frame(MIB)).unwrap();
        assert!(!signs.cut.is_cancelled());
        assert_eq!(outbox.share(frame(1)), Err(TooSlow));
    }

    #[tokio::test]
    async fn a_document_finds_the_memory_that_was_claimed_for_it() {
        let ledger = Ledger::new(4 * MIB);
        let ana = somebody();
        let (mut outbox, mut mail, _signs) = outbox(ledger.clone(), ana);
        outbox.make_room(ledger.take(ana, Purpose::Have, 2 * MIB).unwrap());
        // Something small before it does not take that.
        outbox.send(frame(100), &mut Unread::default()).unwrap();
        let mut document = vec![0; 2 * MIB - 1_000];
        // As every frame with a document begins.
        document[0] = 0x67;
        outbox
            .send(document.into(), &mut Unread::default())
            .unwrap();
        assert_eq!(ledger.taken(Owner::All), 2 * MIB - 900);
        drop((mail.next().await, mail.next().await));
        assert_eq!(ledger.taken(Owner::All), 0);
    }

    /// Many get the same bytes, and one of them reads slowly.
    #[tokio::test]
    async fn a_document_for_many_counts_once_until_the_last_one_has_read_it() {
        let ledger = Ledger::new(40 * MIB);
        let mut unread = Unread::default();
        let mut document = vec![0; 3 * MIB];
        document[0] = 0x67;
        let document = Bytes::from(document);
        let mut mails = Vec::new();
        for _ in 0..50 {
            let who = somebody();
            let (mut outbox, mail, _signs) = outbox(ledger.clone(), who);
            outbox.make_room(ledger.take(who, Purpose::Have, 3 * MIB).unwrap());
            outbox.send(document.clone(), &mut unread).unwrap();
            mails.push(mail);
        }
        assert_eq!(ledger.taken(Owner::All), 3 * MIB);
        let mut last = mails.pop().unwrap();
        for mut mail in mails {
            drop(mail.next().await);
        }
        assert_eq!(ledger.taken(Owner::All), 3 * MIB);
        // Another one is somewhere else.
        let who = somebody();
        let (mut outbox, mail, _signs) = outbox(ledger.clone(), who);
        let other = Bytes::copy_from_slice(&document);
        outbox.send(other, &mut unread).unwrap();
        assert_eq!(ledger.taken(Owner::All), 6 * MIB);
        drop((last.next().await, mail));
        assert_eq!(ledger.taken(Owner::All), 0);
    }
}
