//! Looking up what everybody with a page open may do now.
//!
//! One change of access can concern every socket of a workspace, and text waits until it is known what became of each.
//! So one question answers for all of them. While it is asked, more can happen: then it is asked again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::task::JoinSet;
use tokio::time::{Interval, MissedTickBehavior, interval_at};
use tokio_util::sync::CancellationToken;
use zettel_api::WorkspaceId;
use zettel_db::{Db, DbError, Visit, in_time};

use super::{Watched, Watchers};
use crate::collab::{now, sleep_until};

/// Workspaces that are looked at at the same time. The database has 20 connections.
const AT_ONCE: usize = 4;
/// How many sockets one question is about.
const TOGETHER: usize = 1_000;
/// Between two pauses after the database did not answer.
const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(5);

/// When the sockets of a workspace are looked at.
#[derive(Debug, Default)]
pub(super) struct Looks {
    /// Since when somebody waits for it.
    due: Option<Instant>,
    /// Also those of whom nothing was heard.
    everybody: bool,
    is_looking: bool,
    /// So many in a row had no answer.
    failures: u32,
    not_before: Option<Instant>,
}

impl Looks {
    pub(super) fn are_due(&mut self) {
        self.due.get_or_insert_with(now);
    }
}

/// The sockets that are looked at together.
pub(super) struct Round {
    watchers: Watchers,
    workspace: WorkspaceId,
    everybody: bool,
    /// Each with the changes that it had heard of before.
    sockets: Vec<(Arc<Watched>, u64)>,
    /// Those that have no answer yet are looked at again, also after a fault.
    answered: usize,
}

impl Drop for Round {
    fn drop(&mut self) {
        let is_done = self.answered == self.sockets.len();
        for (watched, _) in &self.sockets[self.answered..] {
            watched.has_no_answer();
        }
        self.watchers.looked(self, is_done);
    }
}

impl Round {
    #[cfg(test)]
    pub(super) fn people(&self) -> usize {
        self.sockets.len()
    }

    async fn look(mut self, db: Db) {
        if let Err(error) = self.ask(&db).await {
            tracing::warn!(error = ?anyhow::Error::from(error), "nobody knows who may still be on a page");
        }
    }

    async fn ask(&mut self, db: &Db) -> Result<(), DbError> {
        while self.answered < self.sockets.len() {
            let next = self.sockets[self.answered..].iter().take(TOGETHER);
            let visits: Vec<_> = next
                .map(|(watched, _)| Visit {
                    caller: &watched.visitor.caller,
                    page: watched.visitor.page,
                })
                .collect();
            // It has an end: until then this workspace is not looked at again, and text waits for the answer.
            let standings = in_time(db.standings(self.workspace, &visits)).await?;
            let asked = &self.sockets[self.answered..];
            for ((watched, changes), standing) in asked.iter().zip(standings) {
                watched.looked(*changes, standing);
            }
            self.answered += visits.len();
        }
        Ok(())
    }
}

impl Watchers {
    /// The workspace that has waited longest, or else the time to ask again.
    pub(super) fn next_round(&self) -> Result<Round, Option<Instant>> {
        let now = now();
        let mut workspaces = self.lock();
        let waiting = workspaces.iter_mut().filter_map(|(id, theirs)| {
            let due = theirs.looks.due.filter(|_| !theirs.looks.is_looking)?;
            Some((theirs.looks.not_before.unwrap_or(due), *id, theirs))
        });
        let Some((from, workspace, theirs)) = waiting.min_by_key(|(from, id, _)| (*from, id.0))
        else {
            return Err(None);
        };
        if from > now {
            return Err(Some(from));
        }
        let looks = &mut theirs.looks;
        looks.due = None;
        looks.is_looking = true;
        let everybody = std::mem::take(&mut looks.everybody);
        let those = theirs.sockets.values();
        let those = those.filter(|watched| everybody || !watched.is_certain());
        let sockets = those.map(|watched| (Arc::clone(watched), watched.news.borrow().changes));
        Ok(Round {
            watchers: self.clone(),
            workspace,
            everybody,
            sockets: sockets.collect(),
            answered: 0,
        })
    }

    fn looked(&self, round: &Round, is_done: bool) {
        let mut workspaces = self.lock();
        // They may all have left.
        let Some(theirs) = workspaces.get_mut(&round.workspace) else {
            return;
        };
        let looks = &mut theirs.looks;
        looks.is_looking = false;
        if is_done {
            looks.failures = 0;
            looks.not_before = None;
        } else {
            let pause = FIRST_RETRY * (1 << looks.failures.min(10));
            looks.failures += 1;
            looks.not_before = Some(now() + pause.min(LAST_RETRY));
            looks.everybody |= round.everybody;
            looks.are_due();
        }
        drop(workspaces);
        self.wake.notify_one();
    }

    /// A session or token expires in silence.
    pub(super) fn look_at_everybody(&self) {
        for theirs in self.lock().values_mut() {
            theirs.looks.everybody = true;
            theirs.looks.are_due();
        }
    }
}

/// Looks whenever something has happened, and at everybody `every` so often, until `stop`.
pub(in crate::collab) async fn run(
    watchers: Watchers,
    db: Db,
    every: Duration,
    stop: CancellationToken,
) {
    let mut times: Interval = interval_at(tokio::time::Instant::now() + every, every);
    times.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut looking = JoinSet::new();
    let work = async {
        loop {
            let mut at = None;
            while looking.len() < AT_ONCE {
                match watchers.next_round() {
                    Ok(round) => {
                        looking.spawn(round.look(db.clone()));
                    }
                    Err(later) => {
                        at = later;
                        break;
                    }
                }
            }
            tokio::select! {
                () = watchers.wake.notified() => {}
                Some(_) = looking.join_next() => {}
                _ = times.tick() => watchers.look_at_everybody(),
                () = sleep_until(at) => {}
            }
        }
    };
    // `None`: it was stopped, the only way out.
    let _: Option<()> = stop.run_until_cancelled(work).await;
}
