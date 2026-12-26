//! What waits to be written to one socket.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Bytes;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use zettel_collab::CloseReason;
use zettel_collab::frames::is_document;

use super::memory::{Ledger, Load, Owner, Payer, Purpose};
use super::unread::{Part, Unread};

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

/// What a frame takes, for as long as it is there.
#[derive(Debug)]
enum Taken {
    Alone { _load: Load },
    Shared { _part: Part },
}

/// Counts a frame until it is written.
#[derive(Debug)]
pub(super) struct Waits {
    _memory: Taken,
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
        let claimed = if is_document(&frame) {
            self.room.take().or_else(take)
        } else {
            take()
        };
        let is_small = bytes <= SMALL;
        let owners = || self.payer.owners(Purpose::Have);
        let load = claimed.or_else(|| is_small.then(|| self.ledger.weigh(owners(), bytes)));
        let taken = load.map(|load| {
            if is_document(&frame) {
                let part = unread.hand_out(&frame, self.payer, load, &self.cut);
                Taken::Shared { _part: part }
            } else {
                Taken::Alone { _load: load }
            }
        });
        self.push_frame(frame, taken, 0)
    }

    /// Leaves a frame that others on the page get too. The room counts it for everybody together.
    pub(super) fn share(&mut self, frame: Bytes) -> Result<(), TooSlow> {
        let bytes = frame.len();
        let waits = self.shared() + bytes;
        let owners = self.payer.account.map(Owner::Account);
        let owners: Vec<_> = owners.into_iter().collect();
        let has_room = waits <= SHARED || self.ledger.has_room(self.payer, Purpose::Have, bytes);
        let taken = has_room.then(|| Taken::Alone {
            _load: self.ledger.weigh(owners, bytes),
        });
        self.push_frame(frame, taken, bytes)
    }

    fn push_frame(&self, frame: Bytes, taken: Option<Taken>, shared: usize) -> Result<(), TooSlow> {
        let has_place = self.waiting.frames.load(Ordering::Relaxed) < MOST_FRAMES;
        let Some(taken) = taken.filter(|_| has_place) else {
            self.cut.cancel();
            return Err(TooSlow);
        };
        self.waiting.shared.fetch_add(shared, Ordering::Relaxed);
        self.waiting.frames.fetch_add(1, Ordering::Relaxed);
        let waits = Waits {
            _memory: taken,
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

    /// What somebody gets who has the memory for it. As every frame with a document begins.
    fn hand_out(
        ledger: &Ledger,
        payer: Payer,
        document: &Bytes,
        unread: &mut Unread,
    ) -> (Mail, Signs) {
        let (mut outbox, mail, signs) = outbox(ledger.clone(), payer);
        outbox.make_room(ledger.take(payer, Purpose::Have, document.len()).unwrap());
        outbox.send(document.clone(), unread).unwrap();
        (mail, signs)
    }

    fn document(bytes: usize) -> Bytes {
        let mut document = vec![0; bytes];
        document[0] = 0x67;
        document.into()
    }

    /// Many get the same bytes, and one of them reads slowly.
    #[tokio::test]
    async fn a_document_for_many_counts_once_and_only_for_those_who_still_read_it() {
        let ledger = Ledger::new(40 * MIB);
        let of = |who: Payer| ledger.taken(Owner::Account(who.account.unwrap()));
        let mut unread = Unread::default();
        let document = document(3 * MIB);
        let mut readers = Vec::new();
        for _ in 0..48 {
            let who = somebody();
            let (mail, _signs) = hand_out(&ledger, who, &document, &mut unread);
            readers.push((who, mail));
        }
        assert_eq!(ledger.taken(Owner::All), 3 * MIB);
        for (who, _) in &readers {
            assert_eq!(of(*who), MIB / 16);
        }
        let (slow, mut last) = readers.pop().unwrap();
        for (_, mail) in &mut readers {
            drop(mail.next().await);
        }
        assert_eq!(ledger.taken(Owner::All), 3 * MIB);
        assert_eq!(of(slow), 3 * MIB);
        for (who, _) in &readers {
            assert_eq!(of(*who), 0, "they have read it");
        }
        // Whoever comes now shares it with that one.
        let new = somebody();
        let (mut mail, _signs) = hand_out(&ledger, new, &document, &mut unread);
        assert_eq!((of(slow), of(new)), (3 * MIB / 2, 3 * MIB / 2));
        drop(mail.next().await);
        assert_eq!((of(slow), of(new)), (3 * MIB, 0));
        // The same text somewhere else is another one.
        let other = Bytes::copy_from_slice(&document);
        let (other, _signs) = hand_out(&ledger, somebody(), &other, &mut unread);
        assert_eq!(ledger.taken(Owner::All), 6 * MIB);
        drop((last.next().await, other));
        assert_eq!(ledger.taken(Owner::All), 0);
    }

    /// While Ana read them too, he had half of each. Now he has more than he could take.
    #[tokio::test]
    async fn whoever_is_left_with_too_much_to_read_is_cut_off_and_nobody_else() {
        let ledger = Ledger::new(40 * MIB);
        let ana = somebody();
        let colleague = || Payer {
            workspace: ana.workspace,
            ..somebody()
        };
        let (mallory, ben) = (colleague(), colleague());
        let mut pages = Vec::new();
        for _ in 0..4 {
            let (document, mut unread) = (document(4 * MIB), Unread::default());
            let hers = hand_out(&ledger, ana, &document, &mut unread);
            let his = hand_out(&ledger, mallory, &document, &mut unread);
            pages.push((hers, his));
        }
        let _ben = ledger.take(ben, Purpose::Have, 12 * MIB).unwrap();
        let mut reading = Vec::new();
        for ((mut mail, signs), his) in pages {
            drop(mail.next().await);
            assert!(!signs.cut_token().is_cancelled());
            // Whoever is cut off is gone.
            if !his.1.cut_token().is_cancelled() {
                reading.push(his);
            }
        }
        assert_eq!(ledger.taken(Owner::Account(ana.account.unwrap())), 0);
        assert_eq!(reading.len(), 2);
    }
}
