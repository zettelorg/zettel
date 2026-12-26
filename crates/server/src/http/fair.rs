//! Waiting in line when somebody may ask for a lot at once, and all others must not suffer from it. A line is
//! fair by key, such as an account, and not first come, first served:
//!
//! - nobody gets more places than are left for others, so that however many somebody takes and keeps, the next
//!   one finds some, and those who have many get no more until others have as many;
//! - when too many wait, whoever has most waiting is refused, and not whoever comes next;
//! - a crowd may be larger than that for as long as everybody in it gets on. Then only those are refused whose
//!   places have not become free for a while: they wait for themselves.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;

use super::turns::{COME_BACK, Room};
use crate::app_error::AppError;

/// After how long without a place that became free somebody is stuck.
const STUCK: Duration = Duration::from_secs(2);

/// How long the line may get.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Size {
    pub(crate) in_all: Room,
    pub(crate) for_each: Room,
    /// How many more may wait in all while nobody is stuck.
    pub(crate) crowd: usize,
}

/// A line. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct FairLine<K: Eq + Hash + Copy> {
    size: Size,
    people: Arc<Mutex<People<K>>>,
}

/// Names a place in the line. A smaller one has come earlier.
type Id = u64;

#[derive(Debug)]
struct People<K> {
    by_key: HashMap<K, Person>,
    last: Id,
}

#[derive(Debug)]
struct Person {
    /// When they got a place the last time, or one of theirs became free.
    moved: Instant,
    running: Vec<Id>,
    /// Told when it is their turn. Dropped without that, they are refused.
    waiting: VecDeque<(Id, oneshot::Sender<()>)>,
}

impl Person {
    fn new() -> Self {
        Self {
            moved: Instant::now(),
            running: Vec::new(),
            waiting: VecDeque::new(),
        }
    }

    /// Whether they wait for themselves. Whoever has no place yet waits for others.
    fn is_stuck(&self) -> bool {
        !self.running.is_empty() && self.moved.elapsed() >= STUCK
    }
}

/// A place in the line, waiting or running, until it is dropped.
#[derive(Debug)]
pub(crate) struct Place<K: Eq + Hash + Copy> {
    line: FairLine<K>,
    key: K,
    id: Id,
}

impl<K: Eq + Hash + Copy> FairLine<K> {
    pub(crate) fn new(size: Size) -> Self {
        let people = People {
            by_key: HashMap::new(),
            last: 0,
        };
        Self {
            size,
            people: Arc::new(Mutex::new(people)),
        }
    }

    /// Waits for a turn.
    ///
    /// Refuses as `rate_limited` after `patience`, and at once, or while they wait, if it is `key` that has most
    /// waiting when there is no more room.
    pub(crate) async fn turn(&self, key: K, patience: Duration) -> Result<Place<K>, AppError> {
        let (tell, mut told) = oneshot::channel();
        let place = self.enter(key, tell);
        let waiting = async {
            loop {
                match tokio::time::timeout(STUCK, &mut told).await {
                    Ok(told) => return told,
                    // Nobody new may come to notice, because those who are stuck keep them out.
                    Err(_elapsed) => self.people().refuse(&self.size, None),
                }
            }
        };
        match tokio::time::timeout(patience, waiting).await {
            Ok(Ok(())) => Ok(place),
            Ok(Err(_)) | Err(_) => Err(AppError::RateLimited { wait: COME_BACK }),
        }
    }

    fn enter(&self, key: K, tell: oneshot::Sender<()>) -> Place<K> {
        let mut people = self.people();
        people.last += 1;
        let id = people.last;
        let person = people.by_key.entry(key).or_insert_with(Person::new);
        person.waiting.push_back((id, tell));
        people.let_in(&self.size);
        people.refuse(&self.size, Some(key));
        drop(people);
        Place {
            line: self.clone(),
            key,
            id,
        }
    }

    /// Nothing that holds the lock can leave the line half changed, so a panic does not spoil it.
    fn people(&self) -> MutexGuard<'_, People<K>> {
        self.people.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<K: Eq + Hash + Copy> People<K> {
    /// Gives away the places that are free, to whoever has waited longest of those who may have one more.
    fn let_in(&mut self, size: &Size) {
        loop {
            let running: usize = self.by_key.values().map(|it| it.running.len()).sum();
            let free = size.in_all.running.saturating_sub(running);
            let most = size.for_each.running.min(free);
            let may_run = self.by_key.values_mut().filter_map(|person| {
                let first = person.waiting.front()?.0;
                (person.running.len() < most).then_some((first, person))
            });
            let Some((_, next)) = may_run.min_by_key(|(first, _)| *first) else {
                return;
            };
            if let Some((id, tell)) = next.waiting.pop_front() {
                next.running.push(id);
                next.moved = Instant::now();
                // Whoever has gone meanwhile gives the place back when theirs is dropped.
                let _ = tell.send(());
            }
        }
    }

    /// Refuses as many as wait too many: the last of `newcomer`, if they have too many or as many as anybody,
    /// and otherwise the last of whoever has most.
    fn refuse(&mut self, size: &Size, newcomer: Option<K>) {
        while let Some(key) = self.one_too_many(size, newcomer) {
            let person = self.by_key.get_mut(&key);
            if person
                .and_then(|person| person.waiting.pop_back())
                .is_none()
            {
                return;
            }
        }
    }

    fn one_too_many(&self, size: &Size, newcomer: Option<K>) -> Option<K> {
        let count = |person: &Person| person.waiting.len();
        let of_newcomer = newcomer.and_then(|key| self.by_key.get(&key));
        if of_newcomer.map_or(0, count) > size.for_each.waiting {
            return newcomer;
        }
        let in_all: usize = self.by_key.values().map(count).sum();
        if in_all <= size.in_all.waiting {
            return None;
        }
        let is_crowd = in_all <= size.in_all.waiting + size.crowd;
        let people = self.by_key.iter();
        let people = people.filter(|(_, person)| !is_crowd || person.is_stuck());
        let most = people.max_by_key(|(key, person)| (count(person), Some(**key) == newcomer));
        most.map(|(key, _)| *key)
    }
}

impl<K: Eq + Hash + Copy> Drop for Place<K> {
    fn drop(&mut self) {
        let mut people = self.line.people();
        let Some(person) = people.by_key.get_mut(&self.key) else {
            return;
        };
        let before = person.running.len();
        person.running.retain(|id| *id != self.id);
        if person.running.len() < before {
            person.moved = Instant::now();
        }
        person.waiting.retain(|(id, _)| *id != self.id);
        if person.running.is_empty() && person.waiting.is_empty() {
            people.by_key.remove(&self.key);
        }
        people.let_in(&self.line.size);
    }
}

#[cfg(test)]
#[path = "fair_tests.rs"]
mod tests;
