//! How many changes may be on their way at the same time, and of which nobody knows yet whether they are stored.
//!
//! A `COMMIT` can wait for other machines that have a copy of the database (see `lasting.rs`), for as long as those are
//! away. Whoever asked is told after some seconds that nobody knows, and the connection is given up. But Postgres goes on
//! waiting with the session that it had for it, and has only so many of those. If each new change left another one
//! behind, nobody could even read after a while.
//!
//! So whoever changes something takes a [`Place`] first, before a connection, and keeps it until it is certain what
//! became of the change. There are fewer places than connections, so some of those are always left for reading. When
//! nobody knows of any place what became of its change, new changes are refused at once.
//!
//! Every change is on a list from the moment that somebody asks for it. So whoever sends one twice, and runs out of time
//! with the second, hears that the first may still be stored, and not that nothing was.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::anyhow;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use zettel_api::ChangeKey;

use crate::DbError;
use crate::connect::{BODY_POOL_SIZE, POOL_SIZE};
use crate::once::NamedChange;

/// On whose connections something is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    /// What somebody asks for.
    Requests,
    /// What is on pages. Nobody reads on these connections.
    Bodies,
}

impl Lane {
    const fn most(self) -> usize {
        match self {
            Self::Requests => 12,
            Self::Bodies => 8,
        }
    }
}

// Those that are left are for whoever reads.
const _: () = assert!(Lane::Requests.most() + 8 <= POOL_SIZE as usize);
const _: () = assert!(Lane::Bodies.most() <= BODY_POOL_SIZE as usize);

/// How many sessions of Postgres can be left behind, beside the connections that a server has. The documentation says it.
#[cfg(test)]
pub(crate) const MOST_LEFT_BEHIND: usize = Lane::Requests.most() + Lane::Bodies.most();

/// Clones share the places.
#[derive(Debug, Clone)]
pub(crate) struct Places(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    requests: Arc<Semaphore>,
    bodies: Arc<Semaphore>,
    changes: Mutex<Changes>,
}

/// Every change that somebody makes at the moment.
#[derive(Debug, Default)]
struct Changes {
    last: u64,
    under_way: Vec<Change>,
}

#[derive(Debug)]
struct Change {
    number: u64,
    lane: Lane,
    name: Option<NamedChange>,
    stage: Stage,
}

/// How far a change has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Whoever asked waits for it: for its turn, a place, a connection, or the answer to its `COMMIT`.
    UnderWay,
    /// The answer has not come in time, so nobody knows whether it is stored.
    InDoubt,
}

impl Default for Places {
    fn default() -> Self {
        let places = |lane: Lane| Arc::new(Semaphore::new(lane.most()));
        Self(Arc::new(Inner {
            requests: places(Lane::Requests),
            bodies: places(Lane::Bodies),
            changes: Mutex::default(),
        }))
    }
}

impl Places {
    /// Nothing that holds the lock can leave the list half changed, so a panic does not spoil it.
    fn changes(&self) -> MutexGuard<'_, Changes> {
        self.0
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether nobody knows of any place what became of its change.
    pub(crate) fn are_all_in_doubt(&self, lane: Lane) -> bool {
        self.changes().are_all_in_doubt(lane)
    }

    /// Fails if a request with this name is still under way, or nobody knows what became of it. Whoever sends it again
    /// must not hear that nothing was stored.
    pub(crate) fn is_over(&self, name: NamedChange) -> Result<(), DbError> {
        self.are_over(|it| it == name)
    }

    /// The same for every request with this key.
    pub(crate) fn is_key_over(&self, key: ChangeKey) -> Result<(), DbError> {
        self.are_over(|it| it.has_key(key))
    }

    fn are_over(&self, meant: impl Fn(NamedChange) -> bool) -> Result<(), DbError> {
        let changes = self.changes();
        if changes
            .under_way
            .iter()
            .any(|it| it.name.is_some_and(&meant))
        {
            return Err(is_not_over(anyhow!("it was refused the second time")));
        }
        Ok(())
    }

    /// Writes down that somebody is about to change something, before they wait for anything.
    ///
    /// Fails at once if nobody knows what became of the same change, or of so many others that there is no place.
    pub(crate) fn enter(&self, lane: Lane, name: Option<NamedChange>) -> Result<Entrance, DbError> {
        let mut changes = self.changes();
        let mut others = changes.under_way.iter().filter(|it| it.name == name);
        if name.is_some() && others.any(|it| it.stage == Stage::InDoubt) {
            return Err(is_not_over(anyhow!("nobody knows what became of it")));
        }
        if changes.are_all_in_doubt(lane) {
            let error = anyhow!("too many changes wait for the copies of the database");
            return Err(DbError::Unavailable(error));
        }
        let was_there = name.is_some() && changes.under_way.iter().any(|it| it.name == name);
        changes.last += 1;
        let number = changes.last;
        changes.under_way.push(Change {
            number,
            lane,
            name,
            stage: Stage::UnderWay,
        });
        drop(changes);
        Ok(Entrance {
            places: self.clone(),
            number,
            lane,
            name,
            was_there,
        })
    }
}

impl Changes {
    fn are_all_in_doubt(&self, lane: Lane) -> bool {
        let doubts = self.under_way.iter();
        let doubts = doubts.filter(|it| it.lane == lane && it.stage == Stage::InDoubt);
        doubts.count() >= lane.most()
    }
}

fn is_not_over(why: anyhow::Error) -> DbError {
    DbError::OutcomeUnknown(why.context("the same change was sent before and may still be stored"))
}

/// A change that somebody is about to make. It is on the list until this is dropped, and has no place yet.
#[derive(Debug)]
pub(crate) struct Entrance {
    places: Places,
    number: u64,
    lane: Lane,
    name: Option<NamedChange>,
    /// The same change was under way when this one came. It may be over since, and then it may be stored.
    was_there: bool,
}

impl Entrance {
    /// On whose connections it is made.
    pub(super) fn lane(&self) -> Lane {
        self.lane
    }

    /// What to say of a failure while this change waited. That it was not made is no answer for whoever sent it twice, as
    /// long as the other one of the two may be: [`DbError::Unavailable`] would say that nothing is stored.
    pub(super) fn explain(&self, error: DbError) -> DbError {
        match error {
            DbError::Unavailable(cause) if self.was_there || self.is_there() => is_not_over(cause),
            error @ (DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_)) => error,
        }
    }

    /// Whether another request makes the same change now.
    fn is_there(&self) -> bool {
        let changes = self.places.changes();
        let mut others = changes.under_way.iter();
        self.name.is_some() && others.any(|it| it.name == self.name && it.number != self.number)
    }

    /// Waits for a place for `limit` at most, without a connection.
    pub(crate) async fn place(self, limit: Duration) -> Result<Place, DbError> {
        let places = match self.lane {
            Lane::Requests => &self.places.0.requests,
            Lane::Bodies => &self.places.0.bodies,
        };
        let permit = match tokio::time::timeout(limit, Arc::clone(places).acquire_owned()).await {
            Ok(permit) => permit.map_err(|closed| DbError::Internal(closed.into()))?,
            Err(elapsed) => {
                let error = anyhow::Error::from(elapsed).context("waiting to change something");
                return Err(self.explain(DbError::Unavailable(error)));
            }
        };
        Ok(Place {
            entrance: self,
            _permit: permit,
        })
    }
}

impl Drop for Entrance {
    fn drop(&mut self) {
        let mut changes = self.places.changes();
        changes.under_way.retain(|it| it.number != self.number);
    }
}

/// The right to change something. Whoever has it keeps it until it is known what became of that.
#[derive(Debug)]
pub(crate) struct Place {
    // Dropped in this order: whoever gets the place next is not to find the change of the one before it.
    entrance: Entrance,
    _permit: OwnedSemaphorePermit,
}

impl Place {
    /// See [`Entrance::explain`].
    pub(super) fn explain(&self, error: DbError) -> DbError {
        self.entrance.explain(error)
    }

    /// From now on nobody knows what became of the change, until this is dropped.
    pub(super) fn is_in_doubt(&self) {
        let mut changes = self.entrance.places.changes();
        let mut this = changes.under_way.iter_mut();
        if let Some(this) = this.find(|it| it.number == self.entrance.number) {
            this.stage = Stage::InDoubt;
        }
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::ChangeKey;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(5);

    async fn take(
        places: &Places,
        lane: Lane,
        name: Option<NamedChange>,
    ) -> Result<Place, DbError> {
        places.enter(lane, name)?.place(LIMIT).await
    }

    #[tokio::test(start_paused = true)]
    async fn changes_in_doubt_keep_their_places_until_they_are_settled() {
        let places = Places::default();
        let mut taken = Vec::new();
        for _ in 0..Lane::Bodies.most() {
            taken.push(take(&places, Lane::Bodies, None).await.unwrap());
        }
        // All of them are at work, so another one waits.
        let began = tokio::time::Instant::now();
        let waited = take(&places, Lane::Bodies, None).await;
        assert!(matches!(waited, Err(DbError::Unavailable(_))), "{waited:?}");
        assert_eq!(began.elapsed(), LIMIT);
        assert!(!places.are_all_in_doubt(Lane::Bodies));

        taken.iter().for_each(Place::is_in_doubt);
        assert!(places.are_all_in_doubt(Lane::Bodies));
        let began = tokio::time::Instant::now();
        let refused = take(&places, Lane::Bodies, None).await;
        assert!(matches!(refused, Err(DbError::Unavailable(_))));
        assert_eq!(began.elapsed(), Duration::ZERO, "it waited for nothing");
        // What people ask for has places of its own.
        assert!(take(&places, Lane::Requests, None).await.is_ok());

        taken.pop();
        assert!(take(&places, Lane::Bodies, None).await.is_ok());
        drop(taken);
        assert!(places.changes().under_way.is_empty());
    }

    #[tokio::test]
    async fn a_change_that_may_still_be_stored_is_not_said_to_be_undone() {
        let places = Places::default();
        let named = || NamedChange::new(ChangeKey::generate(), "POST", "/", b"");
        let (this, other) = (named(), named());
        let late = || DbError::Unavailable(anyhow!("it took too long"));
        let is_unknown = |error: DbError| matches!(error, DbError::OutcomeUnknown(_));

        let first = take(&places, Lane::Requests, Some(this)).await.unwrap();
        assert!(!is_unknown(first.explain(late())), "it is the only one");
        // The second may wait, and hears the truth if that takes too long, also when the first one is over by then.
        let second = places.enter(Lane::Requests, Some(this)).unwrap();
        assert!(is_unknown(second.explain(late())));
        assert!(places.is_over(this).is_err());
        assert!(places.is_over(other).is_ok());
        first.is_in_doubt();
        let third = places.enter(Lane::Requests, Some(this));
        assert!(
            is_unknown(third.unwrap_err()),
            "there is nothing to wait for"
        );
        drop(first);
        assert!(is_unknown(second.explain(late())));
        drop(second);
        // Nobody else is concerned, nor whoever comes later.
        for name in [Some(this), Some(other), None] {
            let next = places.enter(Lane::Requests, name).unwrap();
            assert!(!is_unknown(next.explain(late())));
        }
        assert!(places.is_over(this).is_ok());
    }
}
