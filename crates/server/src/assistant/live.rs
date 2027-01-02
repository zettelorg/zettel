//! What this server has a model write at the moment, as far as each has come: the answers to questions, and help with
//! texts, of which nothing is stored.
//!
//! An answer is written by a task of its own, and whoever asked reads it by asking again and again what is new.
//! So a page that is loaded anew, or a connection that breaks, loses nothing. What is here is in memory only: the
//! database has the question from its beginning, and the answer once it has ended. The task takes it out of here
//! after that, so whoever does not find it here finds its end there.
//!
//! **Nobody is answered who has gone away.** A question that nobody has asked about for [`GONE_AFTER`] is
//! stopped, so that nothing is read and sent for somebody who closed the browser.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{Semaphore, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use zettel_api::{AiConversationId, AiRevision, AiTurnId, UserId, WorkspaceId};
use zettel_db::Scope;
use zettel_db::assistant::{AnswerText, StoredTurn};

/// How long somebody who asks what is new waits for it. A browser gives a request up after 20 seconds.
pub(super) const WAIT: Duration = Duration::from_secs(10);
/// Between two answers to one who asks again at once, and more the longer the text is: each of them has all of it.
const PACE: Duration = Duration::from_millis(150);
const PACE_OF_1000_BYTES: Duration = Duration::from_millis(10);

/// How long nobody has to ask about a question before nobody waits for its answer any more. A tab in the
/// background asks as well.
pub(super) const GONE_AFTER: Duration = Duration::from_secs(90);

/// How many may wait for news of one question: its person in several tabs. Others are told how it stands at once.
const WATCHERS: usize = 8;

/// How the mark of a page begins.
const MARK: &str = "[[";

/// The most of an answer that is kept while it comes, in bytes: more than is stored, however many of them a character has.
const LONGEST: usize = AnswerText::MAX_CHARS * 4;

/// Something that a model writes for somebody, as much of it as its reader is told beside the text.
pub(super) trait Written: Clone + fmt::Debug + Send + Sync {
    /// What it is known by.
    type Id: Copy + Eq + Hash + fmt::Debug;
    /// What it belongs to. Whoever asks for it has to name that as well.
    type Of: Copy + PartialEq + fmt::Debug + Send + Sync;
}

impl Written for StoredTurn {
    type Id = AiTurnId;
    type Of = AiConversationId;
}

/// One of them, while it is being written.
#[derive(Debug)]
pub(super) struct Live<W: Written> {
    workspace: WorkspaceId,
    person: UserId,
    of: W::Of,
    now: Mutex<Now<W>>,
    /// Another one whenever something changes in `now`.
    revision: watch::Sender<AiRevision>,
    watchers: Semaphore,
    asked_at: Mutex<Instant>,
    /// Its person has stopped it, or has deleted its conversation.
    stopped: CancellationToken,
    /// Its person has asked for another one in its place.
    replaced: CancellationToken,
    /// Its task is done.
    out: CancellationToken,
}

#[derive(Debug)]
struct Now<W> {
    /// All of it but the text.
    turn: W,
    /// What the model writes, as far as it has come.
    text: String,
}

/// A question as it is at one moment.
#[derive(Debug)]
pub(super) struct Seen<W> {
    pub(super) turn: W,
    /// What the model wrote, as it came.
    pub(super) text: String,
    pub(super) revision: AiRevision,
}

impl Seen<StoredTurn> {
    /// It as its reader may have it. Going through a long text takes the processor a while.
    pub(super) fn shown(self) -> StoredTurn {
        StoredTurn {
            answer: AnswerText::of(without_half_a_mark(&self.text)),
            ..self.turn
        }
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<W: Written> Live<W> {
    fn new((workspace, person): (WorkspaceId, UserId), of: W::Of, turn: W) -> Self {
        Self {
            workspace,
            person,
            of,
            now: Mutex::new(Now {
                turn,
                text: String::new(),
            }),
            revision: watch::Sender::new(AiRevision::FIRST),
            watchers: Semaphore::new(WATCHERS),
            asked_at: Mutex::new(Instant::now()),
            stopped: CancellationToken::new(),
            replaced: CancellationToken::new(),
            out: CancellationToken::new(),
        }
    }

    /// Changes what whoever asks is told.
    pub(super) fn change(&self, change: impl FnOnce(&mut W)) {
        change(&mut lock(&self.now).turn);
        self.tell();
    }

    /// Adds what the model writes. What is longer than any answer that is stored is not kept.
    pub(super) fn write(&self, text: &str) {
        let mut now = lock(&self.now);
        let left = LONGEST.saturating_sub(now.text.len());
        now.text += &text[..text.floor_char_boundary(left)];
        drop(now);
        self.tell();
    }

    /// Forgets what the model has written so far.
    pub(super) fn begin_anew(&self) {
        lock(&self.now).text.clear();
        self.tell();
    }

    fn tell(&self) {
        self.revision
            .send_modify(|revision| *revision = revision.next());
    }

    /// The question as it is now, and which state of it that is.
    pub(super) fn now(&self) -> Seen<W> {
        // Before the look: whatever changes in between is news to whoever sends this number back.
        let revision = *self.revision.borrow();
        let now = lock(&self.now);
        Seen {
            turn: now.turn.clone(),
            text: now.text.clone(),
            revision,
        }
    }

    /// Waits until there is something else than in the state `seen`, for some time at most, and a
    /// moment longer, so that a few words come together.
    pub(super) async fn news(&self, seen: AiRevision) {
        *lock(&self.asked_at) = Instant::now();
        if let Ok(_place) = self.watchers.try_acquire() {
            let mut revision = self.revision.subscribe();
            let changed = timeout(WAIT, revision.wait_for(|now| *now != seen)).await;
            // It is over when the sender is gone.
            if let Ok(Ok(_)) = changed.map(|changed| changed.map(drop)) {
                sleep(self.pace()).await;
            }
        }
        *lock(&self.asked_at) = Instant::now();
    }

    fn pace(&self) -> Duration {
        let length = lock(&self.now).text.len() / 1000;
        PACE + PACE_OF_1000_BYTES * u32::try_from(length).unwrap_or(u32::MAX)
    }

    pub(super) fn stop(&self) {
        self.stopped.cancel();
    }

    /// Returns when its task is done with it, and its end is stored.
    pub(super) async fn is_out(&self) {
        self.out.cancelled().await;
    }

    /// Returns when nobody wants the answer any more.
    pub(super) async fn is_not_wanted(&self) {
        tokio::select! {
            () = self.stopped.cancelled() => {}
            () = self.is_forgotten() => {}
        }
    }

    /// Returns when nobody has asked for it for a while, or its person has asked for another one in its place: for
    /// something that is kept nowhere else, also after its end.
    pub(super) async fn is_forgotten(&self) {
        let gone = async {
            loop {
                let until = *lock(&self.asked_at) + GONE_AFTER;
                if until <= Instant::now() {
                    return;
                }
                sleep_until(until).await;
            }
        };
        tokio::select! {
            () = self.replaced.cancelled() => {}
            () = gone => {}
        }
    }
}

/// What a model writes comes in pieces, and nobody is shown half of a mark such as `[[s3`.
pub(super) fn without_half_a_mark(text: &str) -> &str {
    // One that is whole says nothing about what comes behind it.
    let open = text.rfind(MARK).filter(|at| !text[*at..].contains("]]"));
    let at = open.or_else(|| text.ends_with('[').then(|| text.len() - 1));
    // `[[s3, s12` can still become one, and `[[Rent` cannot.
    let can_become_one = |mark: &str| mark.bytes().all(|byte| b"[]s, 0123456789".contains(&byte));
    match at {
        Some(at) if can_become_one(&text[at..]) => &text[..at],
        Some(_) | None => text,
    }
}

/// All of a kind.
#[derive(Debug)]
pub(super) struct AllLive<W: Written> {
    by_id: Mutex<HashMap<W::Id, Arc<Live<W>>>>,
    /// Those that are about to be stored, and are written here after that.
    beginning: Mutex<HashSet<W::Id>>,
}

/// The questions to the assistant.
pub(super) type LiveTurns = AllLive<StoredTurn>;

impl<W: Written> Default for AllLive<W> {
    fn default() -> Self {
        Self {
            by_id: Mutex::default(),
            beginning: Mutex::default(),
        }
    }
}

impl<W: Written> AllLive<W> {
    /// Says of one that it is about to begin, before anybody can hear of it. Hold what this returns until it is entered, or
    /// until it is known that it has not begun.
    pub(super) fn begins(self: &Arc<Self>, id: W::Id) -> Beginning<W> {
        lock(&self.beginning).insert(id);
        Beginning {
            all: Arc::clone(self),
            id,
        }
    }

    /// Whether this server writes it, or is about to. Of one that is stored as `running` it means that somebody answers it.
    pub(super) fn is_here(&self, id: W::Id) -> bool {
        // In this order: what begins is entered before it is taken out of the first.
        lock(&self.beginning).contains(&id) || lock(&self.by_id).contains_key(&id)
    }

    /// Puts one in that has just begun. It is there until what this returns is dropped.
    pub(super) fn enter(
        self: &Arc<Self>,
        scope: &Scope,
        (id, of): (W::Id, W::Of),
        turn: W,
    ) -> Seat<W> {
        let whose = (scope.workspace_id(), scope.user_id());
        self.put(id, Arc::new(Live::new(whose, of, turn)))
    }

    /// The same for a kind of which somebody has one at a time in a workspace: the one before ends by it.
    pub(super) fn enter_alone(
        self: &Arc<Self>,
        scope: &Scope,
        (id, of): (W::Id, W::Of),
        turn: W,
    ) -> Seat<W> {
        let whose = (scope.workspace_id(), scope.user_id());
        self.put_alone(id, Arc::new(Live::new(whose, of, turn)))
    }

    /// All under one lock: of two that come at the same moment the second one finds the first.
    fn put_alone(self: &Arc<Self>, id: W::Id, new: Arc<Live<W>>) -> Seat<W> {
        let whose = (new.workspace, new.person);
        let mut all = lock(&self.by_id);
        for live in all.values() {
            if (live.workspace, live.person) == whose {
                live.stop();
                live.replaced.cancel();
            }
        }
        all.insert(id, Arc::clone(&new));
        drop(all);
        self.seat(id, new)
    }

    fn put(self: &Arc<Self>, id: W::Id, live: Arc<Live<W>>) -> Seat<W> {
        lock(&self.by_id).insert(id, Arc::clone(&live));
        self.seat(id, live)
    }

    fn seat(self: &Arc<Self>, id: W::Id, live: Arc<Live<W>>) -> Seat<W> {
        Seat {
            all: Arc::clone(self),
            id,
            live,
        }
    }

    /// One of the caller. Nobody finds one of somebody else.
    pub(super) fn find(&self, scope: &Scope, of: W::Of, id: W::Id) -> Option<Arc<Live<W>>> {
        let live = lock(&self.by_id).get(&id).cloned()?;
        let is_theirs = live.workspace == scope.workspace_id()
            && live.person == scope.user_id()
            && live.of == of;
        is_theirs.then_some(live)
    }

    /// Whether there is one of which `is_so` says yes.
    pub(super) fn has(&self, is_so: impl Fn(&W) -> bool) -> bool {
        let all = lock(&self.by_id);
        all.values().any(|live| is_so(&lock(&live.now).turn))
    }

    /// Stops what belongs to something that is gone.
    pub(super) fn stop_in(&self, of: W::Of) {
        let live = lock(&self.by_id);
        let there = live.values().filter(|live| live.of == of);
        there.for_each(|live| live.stop());
    }
}

/// One that is about to begin: see [`AllLive::begins`].
pub(super) struct Beginning<W: Written> {
    all: Arc<AllLive<W>>,
    id: W::Id,
}

impl<W: Written> Drop for Beginning<W> {
    fn drop(&mut self) {
        lock(&self.all.beginning).remove(&self.id);
    }
}

/// The place of one among those that are being written. Whoever waits for news of it is told when this is
/// dropped, however the task ends.
pub(super) struct Seat<W: Written> {
    all: Arc<AllLive<W>>,
    id: W::Id,
    pub(super) live: Arc<Live<W>>,
}

impl<W: Written> Drop for Seat<W> {
    fn drop(&mut self) {
        lock(&self.all.by_id).remove(&self.id);
        self.live.out.cancel();
        self.live
            .revision
            .send_modify(|revision| *revision = revision.next());
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
