//! Asking the provider about people again, a few at a time, so that what changes there counts here within minutes:
//! somebody left a group or is gone, or has another name.
//!
//! Whose turn it is, what an answer means and when an account is disabled is for the database (`sso/asking` there).
//! Here are the requests. The provider is not to feel them: a few at once, a pause between two, and longer ones while
//! it is in trouble, in which nobody loses anything. With very many people it takes longer until all had their turn.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use zettel_db::sso::{Asking, GroupRules, Heard, LEASE, Refused, SealedRefreshToken};
use zettel_db::{Db, DbError, in_time};
use zettel_oidc::{LONGEST_REFRESH, Person, RefreshToken, Refreshed, Unrefreshed};

use super::person::Newcomer;
use super::provider::SsoProviderState;
use super::tokens;
use crate::AppState;
use crate::vault::Vault;

/// How many are asked about at once.
const AT_ONCE: usize = 3;

/// Between the beginnings of two. That is 1200 people in five minutes.
const BETWEEN: Duration = Duration::from_millis(250);

/// How often to look whose turn it is, when it is nobody's.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// How long to leave a provider in peace that is in trouble. Each time twice as long.
const PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// How long those that are under way get when the server stops. A token whose answer nobody stores may be lost.
const TO_FINISH: Duration = Duration::from_millis(500);

// Another server would ask with the same token meanwhile.
const _: () = assert!(LONGEST_REFRESH.as_secs() < LEASE.as_secs());

/// What kept the server from asking, until it works again. For the log, which has one line for it, and for admins.
#[derive(Debug, Default)]
pub(super) struct Trouble(Mutex<Option<String>>);

impl Trouble {
    pub(super) fn now(&self) -> Option<String> {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }

    fn set(&self, trouble: Option<String>) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match (now.as_ref(), &trouble) {
            (None, Some(why)) => {
                tracing::warn!(why, "cannot ask the sign-in provider about people");
            }
            (Some(_), None) => {
                tracing::info!("the sign-in provider can be asked about people again")
            }
            (Some(_), Some(_)) | (None, None) => {}
        }
        *now = trouble;
    }
}

/// How one question ended.
#[derive(Debug)]
enum Came {
    /// The provider answered.
    Well,
    /// It did not, or not in a way that can be used.
    Trouble(String),
    /// It was not asked.
    ToNothing,
}

/// Asks about people until `stop` is cancelled. One server runs this once. Without a provider that is to be asked, it
/// ends at once.
pub async fn run_sso_questions(state: AppState, stop: CancellationToken) {
    let provider = state.sso().filter(|sso| sso.vault().is_some());
    let Some(provider) = provider.cloned() else {
        return;
    };
    let asker = Arc::new(Asker {
        db: state.db().clone(),
        provider,
        knows_groups: AtomicBool::new(true),
        unstored: Unstored::default(),
    });
    let mut tasks = JoinSet::new();
    let mut turns = Turns::new();
    while !stop.is_cancelled() {
        tokio::select! {
            () = stop.cancelled() => {}
            Some(done) = tasks.join_next(), if !tasks.is_empty() => {
                turns.after(done, &asker.provider.trouble);
            }
            () = sleep_until(turns.next) => {
                if tasks.len() < AT_ONCE {
                    asker.begin(&mut tasks, &mut turns).await;
                } else {
                    turns.next = Instant::now() + BETWEEN;
                }
            }
        }
    }
    let finished = async { while tasks.join_next().await.is_some() {} };
    if timeout(TO_FINISH, finished).await.is_err() {
        tracing::debug!("somebody whom the server was asking about is asked about again");
    }
}

/// When to ask next.
#[derive(Debug)]
struct Turns {
    next: Instant,
    pause: Duration,
    paused_until: Instant,
    /// Until then it is known that the tokens in the database are those that this server has looked after.
    watched_until: Instant,
}

impl Turns {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            next: now,
            pause: PAUSE,
            paused_until: now,
            watched_until: now,
        }
    }

    /// Several that began together fail for the same reason, and count as one.
    fn after(&mut self, done: Result<Came, tokio::task::JoinError>, trouble: &Trouble) {
        match done {
            Ok(Came::Well) => {
                self.pause = PAUSE;
                trouble.set(None);
            }
            Ok(Came::Trouble(why)) => {
                trouble.set(Some(why));
                let now = Instant::now();
                if now >= self.paused_until {
                    self.paused_until = now + self.pause;
                    self.pause = LONGEST_PAUSE.min(self.pause * 2);
                }
                self.next = self.next.max(self.paused_until);
            }
            Ok(Came::ToNothing) => {}
            Err(panic) => tracing::error!(?panic, "asking the sign-in provider failed"),
        }
    }

    fn in_(&mut self, time: Duration) {
        self.next = Instant::now() + time;
    }
}

struct Asker {
    db: Db,
    provider: Arc<SsoProviderState>,
    /// Until the provider names no groups for somebody the first time. That is in the log once for each run of the
    /// server, and not every five minutes.
    knows_groups: AtomicBool,
    unstored: Unstored,
}

impl Asker {
    async fn begin(self: &Arc<Self>, tasks: &mut JoinSet<Came>, turns: &mut Turns) {
        // As soon as the database is there again, somebody whose answer waits could be asked about once more, with the
        // token that was used for it. The provider may then end the good one.
        if self.unstored.is_any() {
            turns.in_(TRY_AGAIN);
            return;
        }
        match self.next(turns).await {
            Ok(Some(asking)) => {
                turns.in_(BETWEEN);
                let asker = Arc::clone(self);
                tasks.spawn(async move { asker.ask(&asking).await });
            }
            Ok(None) => turns.in_(LOOK_AGAIN),
            Err(error) => {
                tracing::warn!(?error, "cannot look whom to ask the sign-in provider about");
                turns.in_(TRY_AGAIN);
            }
        }
    }

    async fn next(&self, turns: &mut Turns) -> Result<Option<Asking>, DbError> {
        if turns.watched_until <= Instant::now() {
            in_time(self.db.watch_over_tokens()).await?;
            turns.watched_until = Instant::now() + LOOK_AGAIN;
        }
        let issuer = &self.provider.config().issuer;
        in_time(self.db.ask_about(issuer)).await
    }

    async fn ask(&self, asking: &Asking) -> Came {
        let opened = self.provider.vault().zip(self.token(asking));
        let Some((vault, token)) = opened else {
            tracing::warn!(
                user = %asking.user_id().0,
                "no secret key that is set opens what the sign-in provider is asked with about somebody. It is kept, and tried \
                 again at the next start. Their next sign-in brings another one"
            );
            let store = || in_time(self.db.set_token_aside(asking));
            self.unstored.store(store).await;
            return Came::ToNothing;
        };
        match self
            .provider
            .client()
            .refresh(&token, asking.subject())
            .await
        {
            Ok(Refreshed::Known { person, next }) => {
                self.known(asking, *person, sealed(vault, next.as_ref(), asking))
                    .await;
                Came::Well
            }
            Ok(Refreshed::Refused) => {
                let store = || in_time(self.db.was_refused(asking));
                let refused = self.unstored.store(store).await;
                log_refusal(asking, refused);
                Came::Well
            }
            Err(Unrefreshed::NotAsked(error)) => {
                let store = || in_time(self.db.was_not_asked(asking));
                self.unstored.store(store).await;
                Came::Trouble(error.to_string())
            }
            Err(Unrefreshed::Unanswered(error)) => {
                let store = || in_time(self.db.got_no_answer(asking));
                self.unstored.store(store).await;
                Came::Trouble(error.to_string())
            }
            Err(Unrefreshed::Unusable { error, next }) => {
                let next = sealed(vault, next.as_ref(), asking);
                let next = next.as_ref();
                let store = || in_time(self.db.was_answered_badly(asking, next));
                self.unstored.store(store).await;
                Came::Trouble(error.to_string())
            }
        }
    }

    fn token(&self, asking: &Asking) -> Option<RefreshToken> {
        tokens::open(self.provider.vault()?, asking)
    }

    /// What the provider says counts as after a sign-in, but nobody is there to be told that something failed: it is
    /// tried again the next time.
    async fn known(&self, asking: &Asking, person: Person, next: Option<SealedRefreshToken>) {
        let config = self.provider.config();
        let newcomer = Newcomer::new(person, next);
        let said = newcomer.at(&config.issuer);
        let groups = newcomer.groups();
        let admins = config.admin_group.as_deref();
        let store = || {
            let known = groups.as_ref().ok().copied();
            let said = &said;
            in_time(self.db.still_there(asking, said, (known, admins)))
        };
        if self.unstored.store(store).await != Some(Heard::InTime) {
            return;
        }
        // Only now: a rule that somebody sets after this look has everybody asked about again, also this person.
        let settings = config.group_rules();
        let Some(all) = self
            .unstored
            .store(|| in_time(self.db.sso_rules_with(settings)))
            .await
        else {
            return;
        };
        let rules = all.rules();
        self.note_groups(groups.is_ok(), rules);
        let groups = groups.ok();
        if rules.is_empty() {
            return;
        }
        // What the rules name and nobody has made is said when somebody signs in.
        let user = asking.user_id();
        let following = self.db.follow_groups(user, rules, groups);
        if let Err(error) = following.await {
            tracing::warn!(?error, user = %user.0, "the groups of somebody are not followed yet");
        }
    }

    /// It is about one person, and others may have groups. So it is said once, and not again after somebody who has some.
    fn note_groups(&self, are_known: bool, rules: GroupRules<'_>) {
        // Nobody stops being an admin either, while it does not say.
        let matters = self.provider.config().admin_group.is_some() || rules.name_a_group();
        if are_known || !matters {
            return;
        }
        if self.knows_groups.swap(false, Ordering::Relaxed) {
            tracing::warn!(
                "the sign-in provider does not say which groups somebody is in, so nothing is taken from them"
            );
        }
    }
}

/// How many answers wait for the database. Each has the only copy of a token that is good.
#[derive(Debug, Default)]
struct Unstored(AtomicUsize);

impl Unstored {
    fn is_any(&self) -> bool {
        self.0.load(Ordering::Acquire) > 0
    }

    /// Stores what came of it, for as long as it takes while the database is gone: nobody else knows it. `None` if it
    /// cannot be stored.
    async fn store<T, F: Future<Output = Result<T, DbError>>>(
        &self,
        store: impl Fn() -> F,
    ) -> Option<T> {
        let mut waiting = None;
        loop {
            match store().await {
                Ok(stored) => return Some(stored),
                Err(DbError::Unavailable(_) | DbError::OutcomeUnknown(_)) => {
                    waiting.get_or_insert_with(|| Waiting::begin(&self.0));
                    sleep(TRY_AGAIN).await;
                }
                Err(
                    error @ (DbError::Constraint { .. }
                    | DbError::Refused(_)
                    | DbError::RefusedNamed { .. }
                    | DbError::Internal(_)),
                ) => {
                    tracing::error!(?error, "what the sign-in provider said was not stored");
                    return None;
                }
            }
        }
    }
}

/// An answer that waits for the database, for as long as this is there.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn begin(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn sealed(
    vault: &Vault,
    next: Option<&RefreshToken>,
    asking: &Asking,
) -> Option<SealedRefreshToken> {
    let sealed = tokens::seal(vault, next?, asking.subject());
    sealed
        .inspect_err(|error| tracing::error!(?error, "the next token was not kept"))
        .ok()
}

fn log_refusal(asking: &Asking, refused: Option<Refused>) {
    let user = asking.user_id().0;
    match refused {
        Some(Refused::Suspended) => {
            tracing::warn!(%user, "the sign-in provider has let somebody go, and their account is suspended");
        }
        Some(Refused::LastAdmin) => tracing::warn!(
            %user,
            "the sign-in provider has let the last admin of this server go: they are signed out where they came in \
             through it, and their account stays"
        ),
        Some(Refused::GivenUp) => tracing::info!(
            %user,
            "the sign-in provider cannot be asked about somebody before they sign in again"
        ),
        Some(Refused::Open) => {
            tracing::info!(%user, "the sign-in provider refuses to say anything about somebody");
        }
        Some(Refused::TooLate) | None => {}
    }
}

#[cfg(test)]
#[path = "asking_tests.rs"]
mod tests;
