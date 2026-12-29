//! Waiting for something, without guessing how long it takes.
//!
//! A test never sleeps for a time that it hopes is enough. It names what it waits for, looks until that is so,
//! and gives up after [`patience`] with what it saw last. This is the one place in Rust that looks again after a
//! pause, and the one place that says how long a test waits: `ratchet:waits` fails on a sleep anywhere else.

use std::fmt::Debug;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::TestDb;

/// What nextest calls the profile of the run in which the tests share the machine with others.
const SHARED: &str = "ci";

/// How long a test waits for something before it says that it never came: longer than anything takes, and
/// shorter than nextest waits before it ends a test, so that the test can still say what it waited for. That is
/// a minute on the machine of a developer and six minutes in the profile `ci` (`.config/nextest.toml`), where
/// the machine is several times slower and other jobs run beside this one.
#[must_use]
pub fn patience() -> Duration {
    let shared = std::env::var("NEXTEST_PROFILE").is_ok_and(|profile| profile == SHARED)
        || std::env::var_os("CI").is_some();
    Duration::from_secs(if shared { 150 } else { 30 })
}

/// Between two looks.
const MOMENT: Duration = Duration::from_millis(2);

/// The limit of a measurement that somebody runs by hand, for [`until_within`]: it takes as long as its numbers
/// are large, and an hour is no limit for it.
pub const AS_LONG_AS_IT_TAKES: Duration = Duration::from_secs(60 * 60);

/// What one look found.
#[derive(Debug)]
pub enum Seen<T> {
    /// What was waited for.
    Yes(T),
    /// Something else, in words for whoever reads why a test gave up.
    NotYet(String),
}

/// Looks again and again until `look` finds what is waited for, and returns it. `what` and what was seen last
/// are for whoever reads why it never came.
///
/// Not for a test that has stopped its clock: there nothing takes time, and [`passes`] moves it.
///
/// # Errors
///
/// Fails if looking does, or after [`patience`].
pub async fn until_seen<T>(what: &str, look: impl AsyncFnMut() -> Result<Seen<T>>) -> Result<T> {
    until_within(what, patience(), MOMENT, look).await
}

/// The same with a limit and a pause of its own, for the few things that [`patience`] is wrong for: what takes
/// longer than anything else, such as a large corpus that is read into an index, and a measurement that looking
/// often would disturb. A look that does not end is given up at the limit as well.
///
/// # Errors
///
/// Fails if looking does, or after `limit`.
pub async fn until_within<T>(
    what: &str,
    limit: Duration,
    pause: Duration,
    mut look: impl AsyncFnMut() -> Result<Seen<T>>,
) -> Result<T> {
    let began = Instant::now();
    let mut last = "no look has ended".to_owned();
    loop {
        let left = limit.saturating_sub(began.elapsed());
        match tokio::time::timeout(left, look()).await {
            Ok(seen) => match seen? {
                Seen::Yes(found) => return Ok(found),
                Seen::NotYet(seen) => last = seen,
            },
            Err(_never) => last = format!("a look that did not end, and before it: {last}"),
        }
        if began.elapsed() >= limit {
            bail!("it never came to this in {limit:?}: {what}. Seen last: {last}");
        }
        tokio::time::sleep(pause).await;
    }
}

/// Looks again and again until it is so.
///
/// # Errors
///
/// Fails as [`until_seen`] does.
pub async fn until(what: &str, mut is_so: impl AsyncFnMut() -> Result<bool>) -> Result<()> {
    until_seen(what, async || {
        Ok(if is_so().await? {
            Seen::Yes(())
        } else {
            Seen::NotYet("it is not so".to_owned())
        })
    })
    .await
}

/// Looks again and again until `look` finds exactly `expected`.
///
/// # Errors
///
/// Fails as [`until_seen`] does, and says what was found instead.
pub async fn until_equal<T: PartialEq + Debug>(
    what: &str,
    expected: &T,
    mut look: impl AsyncFnMut() -> Result<T>,
) -> Result<()> {
    until_seen(what, async || {
        let found = look().await?;
        Ok(if found == *expected {
            Seen::Yes(())
        } else {
            Seen::NotYet(format!("{found:?}, and not {expected:?}"))
        })
    })
    .await
}

/// Looks again and again until `look` finds something, and returns it.
///
/// # Errors
///
/// Fails as [`until_seen`] does.
pub async fn until_some<T>(
    what: &str,
    mut look: impl AsyncFnMut() -> Result<Option<T>>,
) -> Result<T> {
    until_seen(what, async || {
        Ok(match look().await? {
            Some(found) => Seen::Yes(found),
            None => Seen::NotYet("nothing".to_owned()),
        })
    })
    .await
}

/// Waits until a query returns something.
///
/// # Errors
///
/// Fails as [`until_seen`] does.
pub async fn until_found(db: &TestDb, sql: &'static str) -> Result<()> {
    until(sql, async || Ok(!db.texts(sql, &[]).await?.is_empty())).await
}

/// The same for a test that has no runtime: it looks from the thread that it is on.
///
/// # Panics
///
/// After [`patience`], with `what` and what `seen` says then.
#[track_caller]
pub fn wait_until(what: &str, mut is_so: impl FnMut() -> bool, seen: impl Fn() -> String) {
    let began = Instant::now();
    while !is_so() {
        assert!(
            began.elapsed() < patience(),
            "it never came to this: {what}. Seen last: {}",
            seen()
        );
        std::thread::sleep(MOMENT);
    }
}

/// Lets `time` pass on the clock of a test that has stopped it (`start_paused`, `tokio::time::pause()`). Nothing
/// waits: everything that is due until then runs, in the order of its time.
///
/// # Panics
///
/// On a clock that runs. There a test waits for what it waits for, with [`until`].
pub async fn passes(time: Duration) {
    // Refuses a clock that runs, and moves a stopped one by nothing.
    tokio::time::advance(Duration::ZERO).await;
    tokio::time::sleep(time).await;
}

impl TestDb {
    /// Waits until at least so many statements wait for a lock that another session holds, which is how a test
    /// knows that somebody has come to the point at which they have to wait.
    ///
    /// # Errors
    ///
    /// Fails as [`until_seen`] does.
    pub async fn until_waiting(&self, count: usize) -> Result<()> {
        let waiting = "SELECT pid::text FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event_type = 'Lock'";
        until_seen("statements wait for a lock", async || {
            let now = self.texts(waiting, &[]).await?.len();
            Ok(if now >= count {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{now} of {count} wait"))
            })
        })
        .await
    }
}
