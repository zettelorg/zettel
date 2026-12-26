//! Keeps what was read from the provider, and decides when to read it again.

use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::Error;

/// How long something is used, from the moment the reading began. It is also the longest time that a
/// key the provider has withdrawn can still count, so there is no exception while the provider
/// cannot be read.
const FRESH: Duration = Duration::from_secs(3600);
/// How long to wait after reading before a failure or an unknown key is a reason to read again.
const PAUSE: Duration = Duration::from_secs(10);

/// How new the answer has to be.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Need {
    /// At most an hour old.
    Fresh,
    /// Read again, unless that happened within the last ten seconds.
    Renewed,
    /// Read from now on: the reading must have begun after this moment. A failure within the last
    /// ten seconds is still believed.
    Since(Instant),
}

/// Something that was read, and when the reading began and ended.
pub(crate) struct Seen<T> {
    pub(crate) value: Arc<T>,
    pub(crate) began: Instant,
    ended: Instant,
}

impl<T> Seen<T> {
    /// Whether it was read so short a time ago that asking again would tell nothing new.
    pub(crate) fn is_recent(&self) -> bool {
        self.ended.elapsed() < PAUSE
    }
}

impl<T> Clone for Seen<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            ..*self
        }
    }
}

struct Failure {
    error: Error,
    ended: Instant,
}

/// The last good answer, and the failure that came after it, if one did.
struct Known<T> {
    good: Option<Seen<T>>,
    failure: Option<Failure>,
}

type Outcome<T> = Result<Seen<T>, Failure>;

pub(crate) struct Cache<T> {
    known: Mutex<Known<T>>,
    /// The one reading that is under way. It is a task of its own, so it goes on and counts even if
    /// everybody who waits for it hangs up. Whoever holds the lock waits for it, the others wait
    /// for the lock. Dropping the cache aborts it.
    reading: AsyncMutex<JoinSet<Outcome<T>>>,
    /// Told whenever something was recorded.
    recorded: Notify,
}

impl<T> Known<T> {
    /// What is known, if it satisfies `need`.
    fn answer(&self, need: Need) -> Option<Result<Seen<T>, Error>> {
        let good = self.good.as_ref();
        let satisfies = |seen: &&Seen<T>| match need {
            Need::Fresh => seen.began.elapsed() < FRESH,
            Need::Renewed => self.failure.is_none() && seen.ended.elapsed() < PAUSE,
            Need::Since(moment) => self.failure.is_none() && seen.began >= moment,
        };
        if let Some(seen) = good.filter(satisfies) {
            return Some(Ok(seen.clone()));
        }
        let failure = self.failure.as_ref()?;
        (failure.ended.elapsed() < PAUSE).then(|| Err(failure.error.clone()))
    }

    /// Only a good answer replaces a good one. A failure says nothing about what is known, whatever
    /// it is: it may be the page of a proxy while the provider restarts.
    fn record(&mut self, outcome: Outcome<T>) {
        match outcome {
            Ok(seen) => {
                *self = Self {
                    good: Some(seen),
                    failure: None,
                };
            }
            Err(failure) => self.failure = Some(failure),
        }
    }
}

impl<T: Send + Sync + 'static> Cache<T> {
    pub(crate) fn new() -> Self {
        Self {
            known: Mutex::new(Known {
                good: None,
                failure: None,
            }),
            reading: AsyncMutex::new(JoinSet::new()),
            recorded: Notify::new(),
        }
    }

    fn with_known<R>(&self, f: impl FnOnce(&mut Known<T>) -> R) -> R {
        f(&mut self.known.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The last good answer, however old. Never waits.
    pub(crate) fn last(&self) -> Option<Arc<T>> {
        self.with_known(|known| known.good.as_ref().map(|seen| Arc::clone(&seen.value)))
    }

    /// An answer that satisfies `need`. If that takes a new reading, everybody who needs one at the
    /// same time shares it. Those whom the known answer satisfies do not wait for it.
    pub(crate) async fn get<F>(&self, need: Need, read: impl Fn() -> F) -> Result<Seen<T>, Error>
    where
        F: Future<Output = Result<T, Error>> + Send + 'static,
    {
        loop {
            // Before the look at what is known, so that nothing recorded after it is missed.
            let mut recorded = pin!(self.recorded.notified());
            recorded.as_mut().enable();
            if let Some(answer) = self.with_known(|known| known.answer(need)) {
                return answer;
            }
            // The lock is a queue, and those ahead may need another reading. What they get in the
            // meantime may be enough here.
            let mut reading = tokio::select! {
                reading = self.reading.lock() => reading,
                () = recorded => continue,
            };
            if let Some(answer) = self.with_known(|known| known.answer(need)) {
                return answer;
            }
            if reading.is_empty() {
                reading.spawn(timed(read()));
            }
            // One that others left behind may be too old for `need`. The next round starts another.
            if let Some(done) = reading.join_next().await {
                let interrupted = |_| Error::unavailable("reading its documents was interrupted");
                let outcome = done.map_err(interrupted)?;
                self.with_known(|known| known.record(outcome));
                self.recorded.notify_waiters();
            }
        }
    }
}

async fn timed<T>(read: impl Future<Output = Result<T, Error>>) -> Outcome<T> {
    let began = Instant::now();
    let result = read.await;
    let ended = Instant::now();
    match result {
        Ok(value) => Ok(Seen {
            value: Arc::new(value),
            began,
            ended,
        }),
        Err(error) => Err(Failure { error, ended }),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use tokio::time::{advance, sleep, timeout};

    use super::*;

    /// Counts its readings, takes a second for each, and answers with the count or an error.
    #[derive(Clone)]
    struct Source {
        readings: Arc<AtomicU32>,
        trouble: Arc<Mutex<Option<Error>>>,
    }

    impl Source {
        fn new() -> Self {
            Self {
                readings: Arc::default(),
                trouble: Arc::default(),
            }
        }

        fn fails_with(&self, trouble: Option<Error>) {
            *self.trouble.lock().unwrap() = trouble;
        }

        fn count(&self) -> u32 {
            self.readings.load(Ordering::Relaxed)
        }

        fn read(&self) -> impl Future<Output = Result<u32, Error>> + Send + 'static {
            let it = self.clone();
            async move {
                let count = it.readings.fetch_add(1, Ordering::Relaxed) + 1;
                sleep(Duration::from_secs(1)).await;
                let trouble = it.trouble.lock().unwrap().clone();
                trouble.map_or(Ok(count), Err)
            }
        }

        async fn get(&self, cache: &Cache<u32>, need: Need) -> Result<u32, Error> {
            let seen = cache.get(need, || self.read()).await?;
            Ok(*seen.value)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_kept_for_an_hour() {
        let (cache, source) = (Cache::new(), Source::new());
        assert_eq!(cache.last(), None);
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        // The reading took one second already.
        advance(FRESH - Duration::from_secs(2)).await;
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        advance(Duration::from_secs(1)).await;
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(2));
        assert_eq!(cache.last().as_deref(), Some(&2));
    }

    #[tokio::test(start_paused = true)]
    async fn renewing_reads_at_most_every_ten_seconds() {
        let (cache, source) = (Cache::new(), Source::new());
        for _ in 0..5 {
            assert_eq!(source.get(&cache, Need::Renewed).await, Ok(1));
        }
        advance(PAUSE).await;
        for _ in 0..5 {
            assert_eq!(source.get(&cache, Need::Renewed).await, Ok(2));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn many_at_once_share_one_reading() {
        let (cache, source) = (Arc::new(Cache::new()), Source::new());
        for need in [Need::Fresh, Need::Renewed] {
            advance(PAUSE).await;
            let before = source.count();
            let mut all = JoinSet::new();
            for _ in 0..100 {
                let (cache, source) = (Arc::clone(&cache), source.clone());
                all.spawn(async move { source.get(&cache, need).await });
            }
            let answers = all.join_all().await;
            assert!(answers.iter().all(|one| *one == Ok(before + 1)));
            assert_eq!(source.count(), before + 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_fresh_answer_does_not_wait_for_a_renewal() {
        let (cache, source) = (Arc::new(Cache::new()), Source::new());
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        advance(PAUSE).await;
        let mut renewal = JoinSet::new();
        let (shared, slow) = (Arc::clone(&cache), source.clone());
        renewal.spawn(async move { slow.get(&shared, Need::Renewed).await });
        tokio::task::yield_now().await;
        let before = Instant::now();
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        assert_eq!(before.elapsed(), Duration::ZERO);
        assert_eq!(renewal.join_all().await, [Ok(2)]);
    }

    #[tokio::test(start_paused = true)]
    async fn hanging_up_does_not_cause_another_reading() {
        let (cache, source) = (Cache::new(), Source::new());
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        advance(PAUSE).await;
        for _ in 0..20 {
            let impatient = source.get(&cache, Need::Renewed);
            let _ = timeout(Duration::from_millis(10), impatient).await;
        }
        assert_eq!(source.get(&cache, Need::Renewed).await, Ok(2));
        assert_eq!(source.count(), 2);
    }

    /// Whoever needs two readings must not keep those waiting for whom the first is enough.
    #[tokio::test(start_paused = true)]
    async fn nobody_waits_longer_than_for_the_answer_they_need() {
        let (cache, source) = (Arc::new(Cache::new()), Source::new());
        let half = Duration::from_millis(500);
        let _ = timeout(half, source.get(&cache, Need::Fresh)).await;
        let began = Instant::now();
        let mut demanding = JoinSet::new();
        let (shared, other) = (Arc::clone(&cache), source.clone());
        demanding.spawn(async move { other.get(&shared, Need::Since(began)).await });
        tokio::task::yield_now().await;
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "{:?}",
            began.elapsed()
        );
        assert_eq!(demanding.join_all().await, [Ok(2)]);
    }

    /// The lock is a queue. Those ahead in it who need another reading must not matter either.
    #[tokio::test(start_paused = true)]
    async fn nobody_waits_for_those_ahead_of_them() {
        let (cache, source) = (Arc::new(Cache::new()), Source::new());
        let half = Duration::from_millis(500);
        let _ = timeout(half, source.get(&cache, Need::Fresh)).await;
        let began = Instant::now();
        let mut demanding = JoinSet::new();
        for _ in 0..2 {
            let (shared, other) = (Arc::clone(&cache), source.clone());
            demanding.spawn(async move { other.get(&shared, Need::Since(began)).await });
            tokio::task::yield_now().await;
        }
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "{:?}",
            began.elapsed()
        );
        assert_eq!(demanding.join_all().await, [Ok(2), Ok(2)]);
        assert_eq!(source.count(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn an_interruption_leaves_the_last_good_answer() {
        let (cache, source) = (Cache::new(), Source::new());
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        advance(PAUSE).await;
        let down = Error::unavailable("down");
        source.fails_with(Some(down.clone()));
        assert_eq!(source.get(&cache, Need::Renewed).await, Err(down.clone()));
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        assert_eq!(cache.last().as_deref(), Some(&1));
        // Once it is an hour old, the failure counts.
        advance(FRESH).await;
        assert_eq!(source.get(&cache, Need::Fresh).await, Err(down));
    }

    /// The limit counts from the beginning of the reading: the answer may be as old as that.
    #[tokio::test(start_paused = true)]
    async fn nothing_is_used_for_more_than_an_hour_after_it_was_asked_for() {
        let (cache, source) = (Cache::new(), Source::new());
        let asked = Instant::now();
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        source.fails_with(Some(Error::unavailable("down")));
        advance(FRESH - asked.elapsed() - Duration::from_millis(1)).await;
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        advance(Duration::from_millis(1)).await;
        assert!(source.get(&cache, Need::Fresh).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_is_believed_for_ten_seconds() {
        let (cache, source) = (Cache::new(), Source::new());
        let down = Error::unavailable("down");
        source.fails_with(Some(down.clone()));
        for need in [Need::Fresh, Need::Renewed, Need::Since(Instant::now())] {
            assert_eq!(source.get(&cache, need).await, Err(down.clone()));
        }
        source.fails_with(None);
        assert_eq!(source.get(&cache, Need::Fresh).await, Err(down));
        assert_eq!(source.count(), 1);
        advance(PAUSE).await;
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(2));
    }

    #[tokio::test(start_paused = true)]
    async fn asking_for_the_present_reads_again() {
        let (cache, source) = (Cache::new(), Source::new());
        assert_eq!(source.get(&cache, Need::Fresh).await, Ok(1));
        assert_eq!(source.get(&cache, Need::Since(Instant::now())).await, Ok(2));
        let earlier = Need::Since(Instant::now() - Duration::from_secs(1));
        assert_eq!(source.get(&cache, earlier).await, Ok(2));
    }
}
