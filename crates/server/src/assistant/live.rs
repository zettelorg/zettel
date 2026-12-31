//! The questions that this server is answering at the moment, as far as each has come.
//!
//! An answer is written by a task of its own, and whoever asked reads it by asking again and again what is new.
//! So a page that is loaded anew, or a connection that breaks, loses nothing. What is here is in memory only: the
//! database has the question from its beginning, and the answer once it has ended. The task takes it out of here
//! after that, so whoever does not find it here finds its end there.
//!
//! **Nobody is answered who has gone away.** A question that nobody has asked about for [`GONE_AFTER`] is
//! stopped, so that nothing is read and sent for somebody who closed the browser.

use std::collections::HashMap;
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

/// One question that is being answered.
#[derive(Debug)]
pub(super) struct Live {
    workspace: WorkspaceId,
    person: UserId,
    conversation: AiConversationId,
    now: Mutex<Now>,
    /// Another one whenever something changes in `now`.
    revision: watch::Sender<AiRevision>,
    watchers: Semaphore,
    asked_at: Mutex<Instant>,
    /// Its person has stopped it, or has deleted its conversation.
    stopped: CancellationToken,
    /// Its task is done.
    out: CancellationToken,
}

#[derive(Debug)]
struct Now {
    /// All of it but the answer.
    turn: StoredTurn,
    /// What the model writes, as far as it has come.
    text: String,
}

/// A question as it is at one moment.
#[derive(Debug)]
pub(super) struct Seen {
    turn: StoredTurn,
    /// What the model wrote, as it came.
    pub(super) text: String,
    pub(super) revision: AiRevision,
}

impl Seen {
    /// It as its reader may have it. Going through a long text takes the processor a while.
    pub(super) fn shown(self) -> StoredTurn {
        StoredTurn {
            answer: AnswerText::of(without_half_a_mark(&self.text)),
            ..self.turn
        }
    }

    /// The pages that it names, for whoever looks them up before that.
    pub(super) fn turn(&self) -> &StoredTurn {
        &self.turn
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Live {
    fn new(
        (workspace, person): (WorkspaceId, UserId),
        conversation: AiConversationId,
        turn: StoredTurn,
    ) -> Self {
        Self {
            workspace,
            person,
            conversation,
            now: Mutex::new(Now {
                turn,
                text: String::new(),
            }),
            revision: watch::Sender::new(AiRevision::FIRST),
            watchers: Semaphore::new(WATCHERS),
            asked_at: Mutex::new(Instant::now()),
            stopped: CancellationToken::new(),
            out: CancellationToken::new(),
        }
    }

    /// Changes what whoever asks is told.
    pub(super) fn change(&self, change: impl FnOnce(&mut StoredTurn)) {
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
    pub(super) fn now(&self) -> Seen {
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
            () = self.stopped.cancelled() => {}
            () = gone => {}
        }
    }
}

/// What a model writes comes in pieces, and nobody is shown half of a mark such as `[[s3`.
fn without_half_a_mark(text: &str) -> &str {
    let at = text
        .rfind(MARK)
        .or_else(|| text.ends_with('[').then(|| text.len() - 1));
    // `[[s3, s12` can still become one, and `[[Rent` cannot.
    let can_become_one = |mark: &str| mark.bytes().all(|byte| b"[]s, 0123456789".contains(&byte));
    match at {
        Some(at) if !text[at..].contains("]]") && can_become_one(&text[at..]) => &text[..at],
        Some(_) | None => text,
    }
}

/// All of them.
#[derive(Debug, Default)]
pub(super) struct LiveTurns {
    by_id: Mutex<HashMap<AiTurnId, Arc<Live>>>,
}

impl LiveTurns {
    /// Puts a question in that has just begun. It is there until what this returns is dropped.
    pub(super) fn enter(
        self: &Arc<Self>,
        scope: &Scope,
        conversation: AiConversationId,
        turn: StoredTurn,
    ) -> Seat {
        let id = turn.id;
        let whose = (scope.workspace_id(), scope.user_id());
        self.put(id, Arc::new(Live::new(whose, conversation, turn)))
    }

    fn put(self: &Arc<Self>, id: AiTurnId, live: Arc<Live>) -> Seat {
        lock(&self.by_id).insert(id, Arc::clone(&live));
        Seat {
            all: Arc::clone(self),
            id,
            live,
        }
    }

    /// A question of the caller. Nobody finds one of somebody else.
    pub(super) fn find(
        &self,
        scope: &Scope,
        conversation: AiConversationId,
        id: AiTurnId,
    ) -> Option<Arc<Live>> {
        let live = lock(&self.by_id).get(&id).cloned()?;
        let is_theirs = live.workspace == scope.workspace_id()
            && live.person == scope.user_id()
            && live.conversation == conversation;
        is_theirs.then_some(live)
    }

    /// Stops what is being answered in a conversation that is gone.
    pub(super) fn stop_in(&self, conversation: AiConversationId) {
        let live = lock(&self.by_id);
        let there = live
            .values()
            .filter(|live| live.conversation == conversation);
        there.for_each(|live| live.stop());
    }
}

/// The place of a question among those that are being answered. Whoever waits for news of it is told when this is
/// dropped, however the task ends.
pub(super) struct Seat {
    all: Arc<LiveTurns>,
    id: AiTurnId,
    pub(super) live: Arc<Live>,
}

impl Drop for Seat {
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
