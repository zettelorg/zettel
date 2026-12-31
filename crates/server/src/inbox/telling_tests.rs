use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::task::JoinSet;
use tokio::time::Instant;
use zettel_test_support::passes;

use super::*;

/// Pages by their number, each with how many seconds after the start its mentions are due.
struct Pages {
    began: Instant,
    waiting: Mutex<BTreeMap<u32, u64>>,
    /// When each was told, and when it was tried in vain.
    done: Mutex<Vec<(u32, u64, bool)>>,
    /// The database takes nothing of this one until then.
    fails: (u32, u64),
}

impl Pages {
    fn new(waiting: &[(u32, u64)], fails: (u32, u64)) -> Arc<Self> {
        Arc::new(Self {
            began: Instant::now(),
            waiting: Mutex::new(waiting.iter().copied().collect()),
            done: Mutex::default(),
            fails,
        })
    }

    fn now(&self) -> u64 {
        self.began.elapsed().as_secs()
    }

    fn done(&self) -> Vec<(u32, u64, bool)> {
        let done = self.done.lock();
        done.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Waiting for Pages {
    type Page = u32;

    async fn due(&self) -> Result<Vec<u32>, DbError> {
        let waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let due = waiting.iter().filter(|(_, at)| **at <= self.now());
        // Two at a time.
        Ok(due.map(|(page, _)| *page).take(2).collect())
    }

    async fn tell(&self, page: u32) -> Result<(), DbError> {
        let (at, fails) = (self.now(), self.fails);
        let is_told = page != fails.0 || at >= fails.1;
        let mut done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        done.push((page, at, is_told));
        if !is_told {
            return Err(DbError::Unavailable(anyhow::anyhow!("away")));
        }
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.remove(&page);
        Ok(())
    }
}

/// The server that tells them, until this is dropped.
fn goes_on(pages: &Arc<Pages>) -> JoinSet<()> {
    let (mut jobs, pages) = (JoinSet::new(), Arc::clone(pages));
    jobs.spawn(async move { go_on(&*pages).await });
    jobs
}

/// Whoever waits when the server starts is told at once, however many they are, and whoever is due later within the pause
/// after that.
#[tokio::test(start_paused = true)]
async fn everybody_is_told_soon_after_they_are_due() {
    let pages = Pages::new(&[(1, 0), (2, 0), (3, 0), (4, 61)], (0, 0));
    let _jobs = goes_on(&pages);
    passes(Duration::from_secs(1)).await;
    assert_eq!(pages.done(), [(1, 0, true), (2, 0, true), (3, 0, true)]);
    passes(Duration::from_mins(5)).await;
    assert_eq!(pages.done()[3..], [(4, 70, true)]);
}

/// A page that the database does not take is tried again after a pause, not at once, and the one beside it is told.
#[tokio::test(start_paused = true)]
async fn a_page_that_fails_is_tried_again_and_holds_up_no_other() {
    let pages = Pages::new(&[(1, 0), (2, 0)], (1, 15));
    let _jobs = goes_on(&pages);
    passes(Duration::from_mins(1)).await;
    let expected = [(1, 0, false), (2, 0, true), (1, 10, false), (1, 20, true)];
    assert_eq!(pages.done(), expected);
}
