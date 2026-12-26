//! One case: rounds in which everything happens at once, and a look at the pages after each.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use futures_util::future::join_all;
use tokio::time::{sleep, timeout};
use zettel_collab::{Batch, Output, SaveResult};
use zettel_db::Db;
use zettel_db::body::BodyRef;
use zettel_test_support::{TestDb, docker};

use super::known::{Page, name};
use super::trace::Trace;
use super::work::{Ended, Work, is_a_fault, save, was_cleaned};
use super::{Dice, Mix, ROUNDS, Server, again};

/// Half of the sessions that have done something, but that of the lock.
const KILL_SOME: &str = "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
  WHERE datname = current_database() AND pid <> pg_backend_pid() AND query <> '' AND random() < 0.5
    AND pid NOT IN (SELECT pid FROM pg_locks WHERE locktype = 'advisory')";

pub(super) struct Case<'a> {
    pub(super) test_db: &'a TestDb,
    /// Not through the network that breaks.
    pub(super) direct: &'a Db,
    pub(super) dice: Dice,
    pub(super) mix: Mix,
    pub(super) pages: Vec<Page>,
    pub(super) trace: &'a Trace,
    /// How often what happened.
    pub(super) tally: &'a mut BTreeMap<&'static str, u32>,
    pub(super) container: Option<String>,
}

/// What happens beside the saves of one round, and when.
struct Beside {
    cut: Option<Duration>,
    kill: Option<Duration>,
    crash: Option<Duration>,
    takeover: Option<Duration>,
    work: Vec<(Work, BodyRef, Duration)>,
}

impl Beside {
    /// Whether some save may be under way that nobody waits for.
    fn breaks_something(&self) -> bool {
        self.cut.is_some() || self.kill.is_some() || self.crash.is_some()
    }
}

/// What is saved in a round, in up to three saves at once.
struct Saves {
    together: [Vec<Arc<Batch>>; 3],
    patience: [Option<Duration>; 3],
    /// Before the third one starts.
    pause: Duration,
}

impl Case<'_> {
    fn count(&mut self, what: &'static str) {
        *self.tally.entry(what).or_default() += 1;
    }

    pub(super) async fn run(&mut self, server: &mut Server) -> Result<()> {
        for round in 0..ROUNDS {
            self.trace.say(format!("--- round {round}"));
            let done = Box::pin(self.round(server)).await;
            done.with_context(|| format!("round {round}"))?;
            for page in &self.pages {
                let checked = page.check(self.test_db, self.direct).await;
                checked.with_context(|| format!("after round {round}"))?;
            }
            if self.dice.percent(25) {
                let page = self.dice.index(self.pages.len());
                let what = self.pages[page].catch_up(self.direct).await?;
                self.count(what);
            }
        }
        self.finish(server).await
    }

    async fn round(&mut self, server: &mut Server) -> Result<()> {
        self.edit(server).await?;
        let saves = self.saves();
        let beside = self.beside();
        let gave_up = saves.patience.iter().any(Option::is_some);
        let opens = if gave_up || beside.breaks_something() {
            self.mix.opens_again
        } else {
            4
        };
        let everything = Box::pin(self.everything(server, saves, &beside));
        let (ended, newer) = everything.await?;
        let is_fenced = ended.iter().any(|(_, result)| result.is_none());
        ensure!(
            !is_fenced || newer.is_some(),
            "another server writes, and there is none"
        );
        for (batch, result) in ended {
            if let Some(result) = result {
                self.ended(&batch, result).await?;
            }
        }
        if let Some(newer) = newer {
            self.go_on_as_the_old_one(server).await?;
            let old = std::mem::replace(server, newer);
            let closed = timeout(Duration::from_secs(30), old.started.db.close());
            closed.await.context("closing the old server hangs")?;
            for page in &mut self.pages {
                page.open_again(server, self.trace).await?;
            }
        }
        self.listen(server, opens).await
    }

    async fn edit(&mut self, server: &Server) -> Result<()> {
        for at in 0..self.pages.len() {
            let page = &mut self.pages[at];
            if self.dice.percent(60) {
                let unseen = self.mix.deletes_unseen;
                match page.edit(&mut self.dice, unseen, self.trace) {
                    Ok(true) => self.count("died unseen"),
                    Ok(false) => {}
                    Err(closed) => {
                        self.trace.say(format!("{}: {closed:#}", page.name()));
                        page.open_again(server, self.trace).await?;
                        self.count("closed");
                    }
                }
            }
            if self.dice.percent(6) {
                let page = &mut self.pages[at];
                self.trace.say(format!("{}: time passes", page.name()));
                page.open.wait(Duration::from_secs(11));
            }
        }
        Ok(())
    }

    fn saves(&mut self) -> Saves {
        let mut together = [Vec::new(), Vec::new(), Vec::new()];
        let ways = 1 + self.dice.index(3);
        for page in &self.pages {
            if self.dice.percent(75)
                && let Some(batch) = page.open.batch()
            {
                together[self.dice.index(ways)].push(batch);
            }
        }
        // As if somebody had given up the first try, and that went on.
        let some = together.iter().flatten().next().cloned();
        if let Some(batch) = some.filter(|_| self.dice.percent(10)) {
            let has_it =
                |batches: &Vec<Arc<Batch>>| batches.iter().any(|it| Arc::ptr_eq(it, &batch));
            if let Some(other) = together.iter().position(|batches| !has_it(batches)) {
                together[other].push(batch);
                self.count("twice at once");
            }
        }
        let gives_up = self.mix.gives_up;
        let patience = [(); 3].map(|()| self.dice.percent(gives_up).then(|| self.dice.moment(6)));
        Saves {
            together,
            patience,
            pause: self.dice.moment(2),
        }
    }

    fn beside(&mut self) -> Beside {
        let mut work = Vec::new();
        for _ in 0..self.dice.below(4) {
            let what = match self.dice.below(12) {
                at @ 0..=7 => {
                    Work::PAGES[[0, 0, 0, 0, 1, 2, 2, 2][usize::try_from(at).unwrap_or(0)]]
                }
                8 | 9 => Work::Age,
                _ => Work::Clean,
            };
            let page = self.dice.index(self.pages.len());
            work.push((what, self.pages[page].body, self.dice.moment(4)));
        }
        let mut at = |chance| self.dice.percent(chance).then(|| self.dice.moment(6));
        Beside {
            cut: at(8),
            kill: at(6),
            takeover: at(4),
            crash: at(3).filter(|_| self.container.is_some()),
            work,
        }
    }

    /// Does all of it at the same time. Of two saves of one batch the better end counts.
    async fn everything(
        &mut self,
        server: &Server,
        saves: Saves,
        beside: &Beside,
    ) -> Result<(Vec<Ended>, Option<Server>)> {
        let ([a, b, c], [d, e, f]) = (saves.together, saves.patience);
        let (test_db, container) = (self.test_db, self.container.as_deref());
        let work = beside.work.iter();
        let work = work.map(|(work, body, pause)| work.run(server, test_db, (*body, *pause)));
        let (a, b, c, work, (), killed, crashed, newer) = tokio::join!(
            save(server, a, d),
            save(server, b, e),
            async {
                sleep(saves.pause).await;
                save(server, c, f).await
            },
            join_all(work),
            async {
                if let Some(at) = beside.cut {
                    sleep(at).await;
                    server.proxy.cut();
                }
            },
            async {
                if let Some(at) = beside.kill {
                    sleep(at).await;
                    // It may be among those that are killed.
                    let _ = test_db.run(KILL_SOME, &[]).await;
                }
            },
            async {
                if let (Some(at), Some(container)) = (beside.crash, container) {
                    sleep(at).await;
                    docker(&["kill", "-s", "KILL", container]).await?;
                    docker(&["start", container]).await?;
                }
                anyhow::Ok(())
            },
            async {
                match beside.takeover {
                    None => Ok(None),
                    Some(at) => {
                        sleep(at).await;
                        Server::take_over(test_db).await.map(Some)
                    }
                }
            },
        );
        let () = killed;
        crashed?;
        for (what, at) in [
            ("connections cut", beside.cut),
            ("sessions killed", beside.kill),
            ("Postgres killed", beside.crash),
            ("taken over", beside.takeover),
        ] {
            if at.is_some() {
                self.trace.say(what);
                self.count(what);
            }
        }
        for ((work, body, _), done) in beside.work.iter().zip(work) {
            let page = name(*body);
            self.trace.say(format!("{page}: {work:?} beside: {done:?}"));
            match done {
                Ok(what) => self.count(what),
                Err(error) if is_a_fault(&error) => return Err(error),
                Err(_) => self.count("work that failed"),
            }
        }
        let mut ended: Vec<Ended> = Vec::new();
        for (batch, result) in a.into_iter().chain(b).chain(c) {
            match ended
                .iter_mut()
                .find(|(other, _)| Arc::ptr_eq(other, &batch))
            {
                Some((_, known)) if result == Some(SaveResult::Saved) => *known = result,
                Some(_) => {}
                None => ended.push((batch, result)),
            }
        }
        Ok((ended, newer?))
    }

    async fn ended(&mut self, batch: &Arc<Batch>, result: SaveResult) -> Result<()> {
        let of_it = |page: &&mut Page| page.body.page_id() == batch.body().page;
        let page = self.pages.iter_mut().find(of_it).context("no such page")?;
        page.ended(batch, result, self.trace);
        self.count(match result {
            SaveResult::Saved => "saved",
            SaveResult::Locked => "locked",
            SaveResult::Failed => "failed",
            SaveResult::Unclear => "unclear",
            SaveResult::Replaced => "replaced",
            SaveResult::Conflict => {
                let was_cleaned = again(async || was_cleaned(self.test_db, batch).await).await?;
                ensure!(was_cleaned, "a page was opened past a save");
                "saved and cleaned before anybody heard"
            }
            SaveResult::Gone | SaveResult::Damaged => bail!("a save has ended as {result:?}"),
        });
        Ok(())
    }

    /// The old server does not know that there is another one.
    async fn go_on_as_the_old_one(&mut self, old: &Server) -> Result<()> {
        for page in &self.pages {
            let Some(batch) = page.open.batch() else {
                continue;
            };
            for (_, result) in save(old, vec![batch], None).await {
                ensure!(
                    result != Some(SaveResult::Saved),
                    "the old server has saved"
                );
            }
        }
        for page in &self.pages {
            for work in Work::PAGES {
                let done = work
                    .run(old, self.test_db, (page.body, Duration::ZERO))
                    .await;
                ensure!(done.is_err(), "the old server has written: {done:?}");
            }
        }
        Ok(())
    }

    /// Does what the rooms ask for. Some of them break, and are opened again.
    async fn listen(&mut self, server: &Server, opens: u64) -> Result<()> {
        for at in 0..self.pages.len() {
            let page = &mut self.pages[at];
            let said = std::mem::take(&mut page.open.said);
            let is_reloading = said.iter().any(|said| matches!(said, Output::Reload(_)));
            let is_closing = |said: &Output| {
                matches!(said, Output::Evict | Output::Over(_) | Output::Close { .. })
            };
            if is_reloading {
                self.trace.say(format!("{}: read again", page.name()));
                let started = &server.started;
                let body = async || Ok(started.db.open_body(&started.writer, &page.body).await?);
                let body = again(body).await?;
                page.open.reload(crate::body::support::whole(body)?);
                page.is_ending = true;
                self.count("read again");
            } else if page.is_ending && page.open.is_saved()
                || !page.is_ending && said.iter().any(is_closing)
                || page.has_refused()
                || self.dice.percent(opens)
            {
                page.open_again(server, self.trace).await?;
                self.count("opened again");
            }
        }
        Ok(())
    }

    /// Everybody hears in the end.
    async fn finish(&mut self, server: &Server) -> Result<()> {
        self.trace.say("--- the end");
        let began = Instant::now();
        while let Some(batch) = self.pages.iter().find_map(|page| page.open.batch()) {
            ensure!(
                began.elapsed() < Duration::from_secs(60),
                "it is never saved"
            );
            for (batch, result) in save(server, vec![batch], None).await {
                let result = result.context("another server writes")?;
                self.ended(&batch, result).await?;
                if result != SaveResult::Saved {
                    sleep(Duration::from_millis(50)).await;
                }
            }
            self.listen(server, 0).await?;
        }
        for page in &mut self.pages {
            page.check(self.test_db, self.direct).await?;
            page.catch_up(self.direct).await?;
        }
        Ok(())
    }
}
