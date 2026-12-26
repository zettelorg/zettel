//! Everything at once: several pages with two people on each, saves of many pages that run beside each other
//! and beside snapshots, projections, clean-ups and pages that start over, while connections break, sessions
//! are killed, callers give up, and servers are replaced and go on.
//!
//! What was called saved is known by the bytes of the rows that were, whoever wrote them. Each word of it is on
//! the page or in a note, once. And no page is ever opened past a save that is still under way.
//!
//! The steps of a case are the same every time, and what they meet is not. So a failure prints all that
//! happened. For a long run, or to run one case again:
//!
//! ```text
//! ZETTEL_STORM_CASES=2500 cargo nextest run -p zettel-db --no-capture body::storm
//! ZETTEL_STORM_FIRST=1234 ZETTEL_STORM_CASES=1 cargo nextest run -p zettel-db --no-capture body::storm
//! ```
//!
//! Opening a page while a save of it is in its commit is rare with a fast disk. A Postgres with
//! `-c commit_delay=20000 -c commit_siblings=0` makes it frequent, if `fsync` is on.
//!
//! With `ZETTEL_STORM_CONTAINER` it kills Postgres as well, and starts it again. That is the name of the container
//! behind `ZETTEL_TEST_DATABASE_URL`, which needs a port of its own that stays the same: `-p 127.0.0.1:55432:5432`.
//! `--no-capture` runs one test after the other, so that none of them stops the Postgres of another.

mod case;
mod known;
mod trace;
mod work;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use zettel_api::{AccessLevel, ParentRef};
use zettel_db::Db;
use zettel_db::body::{Started, start};
use zettel_test_support::fixtures::{PageWorld, Tree, World};
use zettel_test_support::{Proxy, TestDb};

use crate::support::scope;
use case::Case;
use known::Page;
use trace::Trace;

/// Pages of one case, and how often something happens to them.
const PAGES: usize = 3;
const ROUNDS: usize = 40;

/// The numbers of the cases of each test are this far apart.
const APART: u64 = 1_000_000;

/// How often what happens, in percent.
#[derive(Debug, Clone, Copy)]
struct Mix {
    /// A caller stops waiting for a save.
    gives_up: u64,
    /// A page is opened again while a save may still be under way.
    opens_again: u64,
    /// Somebody types into a block that somebody else deletes.
    deletes_unseen: u64,
}

const USUAL: Mix = Mix {
    gives_up: 12,
    opens_again: 35,
    deletes_unseen: 35,
};

/// Pages are opened again and again past saves that nobody waits for any more.
const OPENING: Mix = Mix {
    gives_up: 40,
    opens_again: 90,
    deletes_unseen: 80,
};

/// Numbers that depend on nothing but the case, so that each has the same steps every time.
struct Dice(u64);

impl Dice {
    /// SplitMix64.
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    fn index(&mut self, length: usize) -> usize {
        usize::try_from(self.below(length as u64)).unwrap_or_default()
    }

    fn percent(&mut self, chance: u64) -> bool {
        self.below(100) < chance
    }

    /// Up to so many milliseconds, in tenths.
    fn moment(&mut self, end: u64) -> Duration {
        Duration::from_micros(100 * self.below(10 * end))
    }
}

/// A server behind a network that breaks.
struct Server {
    started: Started,
    proxy: Proxy,
}

impl Server {
    async fn start(test_db: &TestDb) -> Result<Self> {
        let proxy = Proxy::start(test_db).await?;
        let started = start(&proxy.url()).await?;
        Ok(Self { started, proxy })
    }

    /// Another one takes over from whoever has the lock.
    async fn take_over(test_db: &TestDb) -> Result<Self> {
        again(async || {
            let end = "SELECT pg_terminate_backend(l.pid, 5000)
                         FROM pg_locks l JOIN pg_database d ON d.oid = l.database
                        WHERE l.locktype = 'advisory' AND l.granted AND d.datname = current_database()";
            test_db.run(end, &[]).await?;
            Self::start(test_db).await
        })
        .await
    }
}

/// Tries until it works: a connection may just have been broken, or Postgres is starting.
async fn again<T>(attempt: impl AsyncFn() -> Result<T>) -> Result<T> {
    let began = Instant::now();
    loop {
        match attempt().await {
            Ok(done) => return Ok(done),
            Err(error) if began.elapsed() > Duration::from_secs(40) => {
                return Err(error.context("for 40 s"));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

fn number(name: &str, otherwise: u64) -> Result<u64> {
    match std::env::var(name) {
        Ok(number) => number
            .parse()
            .with_context(|| format!("{name} is no number")),
        Err(_) => Ok(otherwise),
    }
}

/// Runs the cases of one test.
async fn run(part: u64, mix: Mix) -> Result<()> {
    let first = part * APART + number("ZETTEL_STORM_FIRST", 0)?;
    let cases = number("ZETTEL_STORM_CASES", 5)?;
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let direct = Db::from_pool(test_db.pool().clone());
    let member = scope(&direct, &world.a.member, world.a.id).await?;
    let mut server = Server::start(&test_db).await?;
    let mut tally = BTreeMap::new();
    for number in first..first + cases {
        let trace = Trace::default();
        let tree = Tree::new(&test_db, &world.a);
        let parent = ParentRef::Page {
            page_id: pages.root,
        };
        let mut storm = Vec::new();
        for page in 0..PAGES {
            let title = format!("{number} {page}");
            let page = again(async || tree.page(parent, &title).await).await?;
            let access = again(async || {
                let access = direct.page_access(&member, page, AccessLevel::View);
                Ok(access.await?)
            });
            let accounts = [world.a.member.id, world.a.owner.id];
            storm.push(Page::open(&server, access.await?.body(), accounts, &trace).await?);
        }
        // The test makes the pages itself, and does not wait for the disk.
        again(async || test_db.run("CHECKPOINT", &[]).await).await?;
        let mut case = Case {
            test_db: &test_db,
            direct: &direct,
            dice: Dice(number),
            mix,
            pages: storm,
            trace: &trace,
            tally: &mut tally,
            container: std::env::var("ZETTEL_STORM_CONTAINER").ok(),
        };
        if let Err(error) = Box::pin(case.run(&mut server)).await {
            trace.print();
            return Err(error.context(format!("case {number}")));
        }
    }
    println!("{cases} cases from {first}: {tally:?}");
    for what in ["saved", "unclear", "taken over", "died unseen"] {
        ensure!(
            cases < 5 || tally.contains_key(what),
            "too little was tried: {tally:?}"
        );
    }
    server.started.db.close().await;
    test_db.close().await
}

macro_rules! tests {
    ($($name:ident: $part:literal, $mix:ident;)*) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
            async fn $name() -> Result<()> {
                run($part, $mix).await
            }
        )*
    };
}

// In parts, so that they run at the same time.
tests! {
    what_was_called_saved_is_there_once_1: 0, USUAL;
    what_was_called_saved_is_there_once_2: 1, USUAL;
    what_was_called_saved_is_there_once_3: 2, USUAL;
    also_when_pages_are_opened_again_and_again_1: 3, OPENING;
    also_when_pages_are_opened_again_and_again_2: 4, OPENING;
}
