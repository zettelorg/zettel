//! A page on which somebody types while saves fail in every way, it is settled, cleaned and given new
//! documents, and servers come and go. Next to it is a list of the lines that were confirmed: each of them
//! is on the page, once, and nothing else but what was typed and never confirmed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail, ensure};
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use zettel_api::{AccessLevel, BodyPoint, PageId, ParentRef};
use zettel_collab::{
    Batch, CatchUp, LogSeq, Output, Position, SaveResult, StartOverReason, StoredBody,
};
use zettel_db::Scope;
use zettel_db::body::{
    BodyRef, LogPage, NewBody, NewSnapshot, PageContent, Projection, ReadBody, Restart, SaveError,
    Started, Within, start,
};
use zettel_doc::blocks::seed;
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree, World, paragraph};
use zettel_test_support::open_page::{OpenPage, Tab, lines, load};

use super::support::{end, fresh_client, whole};
use crate::support::scope;

/// How a save ends.
#[derive(Debug, Clone, Copy)]
enum Fate {
    /// As the database says.
    Heard,
    /// It is stored, and the answer is lost.
    Lost,
    /// It never got there, and nobody knows.
    Never,
    /// Somebody else has the page.
    Locked,
}

#[derive(Debug, Clone)]
enum Step {
    Type(u8),
    Save(Fate),
    /// Makes a snapshot of what is stored, while so many more saves go on.
    Snapshot {
        saves: u8,
    },
    Project,
    /// Everything that is stored is a week old, and cleaned up if nobody needs it.
    Clean,
    /// From the state as it is, or as it was at the last look.
    StartOver {
        is_stale: bool,
    },
    /// The browser of somebody else catches up.
    Read,
    /// The server dies, and what was not saved with it.
    Crash,
    /// So it does, but another one takes its place, and it does not know.
    TakeOver,
}

fn step() -> impl Strategy<Value = Step> {
    let fate = prop_oneof![
        6 => Just(Fate::Heard),
        2 => Just(Fate::Lost),
        1 => Just(Fate::Never),
        1 => Just(Fate::Locked),
    ];
    prop_oneof![
        24 => (1..4_u8).prop_map(Step::Type),
        24 => fate.prop_map(Step::Save),
        6 => (0..3_u8).prop_map(|saves| Step::Snapshot { saves }),
        5 => Just(Step::Project),
        5 => Just(Step::Clean),
        4 => any::<bool>().prop_map(|is_stale| Step::StartOver { is_stale }),
        9 => Just(Step::Read),
        3 => Just(Step::Crash),
        1 => Just(Step::TakeOver),
    ]
}

/// The document of somebody who only reads, and how far it is.
struct Reader {
    content: StoredBody,
    at: BodyPoint,
}

/// A batch that goes again because nobody knows whether it was stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lost {
    No,
    Yes,
    /// Its rows were in a snapshot, and are cleaned away. The database cannot tell that they were there, so
    /// the room reads the page again, and saves them once more under other numbers.
    Cleaned,
}

/// A server with the room of the page.
struct Run<'a> {
    test_db: &'a TestDb,
    scope: &'a Scope,
    started: &'a mut Started,
    page: PageId,
    open: OpenPage,
    tab: Tab,
    typed: u32,
    /// In the order in which they wait to be saved.
    unsaved: VecDeque<String>,
    confirmed: BTreeSet<String>,
    /// Lines whose author has gone without hearing of them.
    open_ended: BTreeSet<String>,
    seen: Position,
    /// What became of the batch whose answer was lost.
    lost: Lost,
    reader: Option<Reader>,
    tally: &'a mut BTreeMap<&'static str, u32>,
}

impl Run<'_> {
    fn count(&mut self, what: &'static str) {
        *self.tally.entry(what).or_default() += 1;
    }

    async fn body(&self) -> Result<BodyRef> {
        let access = self
            .started
            .db
            .page_access(self.scope, self.page, AccessLevel::View);
        Ok(access.await?.body())
    }

    async fn read(&self) -> Result<ReadBody> {
        whole(self.started.db.read_body(&self.body().await?).await?)
    }

    /// Opens the page again. What was not confirmed may be there or not.
    async fn reopen(&mut self) -> Result<()> {
        self.open_ended.extend(self.unsaved.drain(..));
        self.lost = Lost::No;
        let Started { db, writer, .. } = &*self.started;
        let body = whole(db.open_body(writer, &self.body().await?).await?)?;
        self.open = OpenPage::new(body)?;
        self.tab = self.open.join(self.scope.user_id(), fresh_client())?;
        Ok(())
    }

    async fn step(&mut self, step: &Step) -> Result<()> {
        match step {
            Step::Type(lines) => {
                for _ in 0..*lines {
                    self.typed += 1;
                    let line = format!("w{}", self.typed);
                    self.open.type_line(&mut self.tab, &line)?;
                    self.unsaved.push_back(line);
                }
                Ok(())
            }
            Step::Save(fate) => self.save(*fate).await,
            Step::Snapshot { saves } => self.snapshot(*saves).await,
            Step::Project => self.project().await,
            Step::Clean => self.clean().await,
            Step::StartOver { is_stale } => self.start_over(*is_stale).await,
            Step::Read => self.catch_up().await,
            Step::Crash => {
                self.count("crash");
                self.reopen().await
            }
            Step::TakeOver => self.take_over().await,
        }
    }

    async fn store(&self, batch: &Arc<Batch>) -> Result<SaveResult> {
        let Started { db, writer, .. } = &*self.started;
        let outcomes = db.save_bodies(writer, std::slice::from_ref(batch)).await?;
        Ok(outcomes.first().context("no outcome")?.result())
    }

    async fn save(&mut self, fate: Fate) -> Result<()> {
        let Some(batch) = self.open.batch() else {
            return Ok(());
        };
        let result = match fate {
            Fate::Heard => self.store(&batch).await?,
            Fate::Lost => {
                self.store(&batch).await?;
                SaveResult::Unclear
            }
            Fate::Never => SaveResult::Unclear,
            Fate::Locked => {
                let mut other = self.test_db.pool().begin().await?;
                sqlx::query("SELECT 1 FROM page_doc WHERE page_id = $1 FOR UPDATE")
                    .bind(self.page.0)
                    .execute(&mut *other)
                    .await?;
                let result = self.store(&batch).await?;
                ensure!(result == SaveResult::Locked, "it was saved: {result:?}");
                result
            }
        };
        self.count(match result {
            SaveResult::Saved => "saved",
            SaveResult::Unclear => "unclear",
            SaveResult::Locked => "locked",
            SaveResult::Conflict if self.lost == Lost::Cleaned => "conflict",
            SaveResult::Failed
            | SaveResult::Conflict
            | SaveResult::Gone
            | SaveResult::Replaced
            | SaveResult::Damaged => bail!("a save has ended as {result:?}"),
        });
        match result {
            SaveResult::Unclear if self.lost == Lost::No => self.lost = Lost::Yes,
            SaveResult::Saved | SaveResult::Conflict => self.lost = Lost::No,
            SaveResult::Unclear
            | SaveResult::Locked
            | SaveResult::Failed
            | SaveResult::Gone
            | SaveResult::Replaced
            | SaveResult::Damaged => {}
        }
        self.open.ended(batch.ended(result));
        if result == SaveResult::Saved {
            let saved = self.unsaved.drain(..batch.rows().count());
            self.confirmed.extend(saved);
        }
        let is_reloading = self
            .open
            .said
            .iter()
            .any(|said| matches!(said, Output::Reload(_)));
        ensure!(
            is_reloading == (result == SaveResult::Conflict),
            "the room and the log are not of one mind"
        );
        if is_reloading {
            self.reload().await?;
        }
        Ok(())
    }

    /// The room reads the page again. Its sockets are closed for that, and none of them is ready again before
    /// everything that waited is saved under its new numbers.
    async fn reload(&mut self) -> Result<()> {
        let body = self.body().await?;
        let Started { db, writer, .. } = &*self.started;
        self.open.reload(whole(db.open_body(writer, &body).await?)?);
        while let Some(batch) = self.open.batch() {
            let result = self.store(&batch).await?;
            ensure!(result == SaveResult::Saved, "after a conflict: {result:?}");
            self.open.ended(batch.ended(result));
        }
        self.confirmed.extend(self.unsaved.drain(..));
        self.open.said.clear();
        self.tab = self.open.join(self.scope.user_id(), fresh_client())?;
        Ok(())
    }

    async fn snapshot(&mut self, saves: u8) -> Result<()> {
        let read = self.read().await?;
        for _ in 0..saves {
            self.save(Fate::Heard).await?;
        }
        let rows = u32::try_from(read.content.log.len())?;
        let new = NewSnapshot {
            generation: read.body.generation,
            replaces: LogSeq::new(read.last.seq.get() - rows),
            through: read.last,
            snapshot: load(&read.content, ClientId::random())?.encode_snapshot()?,
        };
        let Started { db, writer, .. } = &*self.started;
        let is_stored = db.store_snapshot(writer, &self.body().await?, &new).await?;
        ensure!(
            is_stored == (rows > 0),
            "a snapshot of {rows} entries: {is_stored}"
        );
        self.count("snapshot");
        Ok(())
    }

    async fn project(&mut self) -> Result<()> {
        let read = self.read().await?;
        let blocks = lines(&read.content)?
            .iter()
            .map(|line| paragraph(line))
            .collect();
        let content = PageContent::new(blocks);
        let projection = Projection {
            at: end(&read),
            content,
        };
        let body = self.body().await?;
        let Started { db, writer, .. } = &*self.started;
        db.store_projection(writer, &body, &projection).await?;
        let plain = db
            .projected_body(&body, usize::MAX)
            .await?
            .and_then(Within::whole)
            .context("it is not projected")?;
        ensure!(plain.at == projection.at.into());
        ensure!(plain.blocks().await? == projection.content.blocks());
        self.count("projection");
        Ok(())
    }

    async fn clean(&mut self) -> Result<()> {
        sqlx::query(
            "UPDATE page_doc_update SET created_at = now() - interval '8 days' WHERE page_id = $1",
        )
        .bind(self.page.0)
        .execute(self.test_db.pool())
        .await?;
        let before = lines(&self.read().await?.content)?;
        let Started { db, writer, .. } = &*self.started;
        let cleaned = db.clean_log(writer).await?;
        ensure!(lines(&self.read().await?.content)? == before);
        if cleaned > 0 && self.lost == Lost::Yes {
            self.lost = Lost::Cleaned;
        }
        self.count(if cleaned > 0 {
            "cleaned"
        } else {
            "nothing to clean"
        });
        Ok(())
    }

    async fn start_over(&mut self, is_stale: bool) -> Result<()> {
        let read = self.read().await?;
        let now = end(&read);
        let from = if is_stale { self.seen } else { now };
        let content = lines(&read.content)?;
        let blocks: Vec<_> = content.iter().map(|line| paragraph(line)).collect();
        let new = NewBody {
            snapshot: seed(&blocks)?,
            content: PageContent::new(blocks),
        };
        let reason = StartOverReason::ManyClients;
        let restart = Restart { reason, from };
        let body = self.body().await?;
        let Started { db, writer, .. } = &*self.started;
        let started = db.start_over(writer, &body, restart, &new).await?;
        ensure!(
            started.is_some() == (from == now),
            "from {from:?} at {now:?}: {started:?}"
        );
        self.seen = now;
        if started.is_none() {
            self.count("not started over");
            return Ok(());
        }
        self.count("started over");
        ensure!(lines(&self.read().await?.content)? == content);
        // The room of the old document finds out from its next save.
        if let Some(batch) = self.open.batch() {
            let refused = self.store(&batch).await?;
            ensure!(refused == SaveResult::Replaced, "{refused:?}");
        }
        self.reopen().await
    }

    /// As a socket does for a browser that comes back.
    async fn catch_up(&mut self) -> Result<()> {
        let body = self.body().await?;
        let db = &self.started.db;
        let read = self.read().await?;
        let point = self.reader.as_ref().map(|reader| reader.at);
        let after = match point {
            Some(point) => {
                let view = db.log_view(&body, &point).await?.context("no such page")?;
                view.catch_up(Some(point))
            }
            None => CatchUp::OtherGeneration,
        };
        let CatchUp::After(mut after) = after else {
            self.count("read the document");
            self.reader = Some(Reader {
                at: end(&read).into(),
                content: read.content,
            });
            return Ok(());
        };
        let mut reader = self.reader.take().context("nobody has read before")?;
        while let LogPage::Entries { updates, last } =
            db.log_after(&body, read.body.generation, after).await?
        {
            reader.content.log.extend(updates);
            after = last.seq;
            reader.at = Position::new(read.body.generation, last).into();
        }
        ensure!(after == read.last.seq, "it ended at {after:?}");
        let (theirs, ours) = (lines(&reader.content)?, lines(&read.content)?);
        ensure!(theirs == ours, "{theirs:?} is not {ours:?}");
        self.reader = Some(reader);
        self.count("caught up");
        Ok(())
    }

    async fn take_over(&mut self) -> Result<()> {
        self.test_db
            .run(
                "SELECT pg_terminate_backend(l.pid, 5000)
                   FROM pg_locks l JOIN pg_database d ON d.oid = l.database
                  WHERE l.locktype = 'advisory' AND l.granted AND d.datname = current_database()",
                &[],
            )
            .await?;
        let newer = start(&self.test_db.url()).await?;
        if let Some(batch) = self.open.batch() {
            let Started { db, writer, .. } = &*self.started;
            let refused = db.save_bodies(writer, &[batch]).await;
            ensure!(matches!(refused, Err(SaveError::Fenced)), "{refused:?}");
        }
        std::mem::replace(self.started, newer).db.close().await;
        self.count("taken over");
        self.reopen().await
    }

    /// What is on the page, against what was confirmed.
    async fn check(&self) -> Result<()> {
        let found = lines(&self.read().await?.content)?;
        let on_page: BTreeSet<_> = found.iter().cloned().collect();
        ensure!(
            on_page.len() == found.len(),
            "a line is there twice: {found:?}"
        );
        let lost: Vec<_> = self.confirmed.difference(&on_page).collect();
        ensure!(lost.is_empty(), "lost: {lost:?}");
        let known = |line: &&String| {
            self.confirmed.contains(*line)
                || self.open_ended.contains(*line)
                || self.unsaved.contains(*line)
        };
        let strange: Vec<_> = on_page.iter().filter(|line| !known(line)).collect();
        ensure!(strange.is_empty(), "nobody typed {strange:?}");
        Ok(())
    }

    async fn steps(&mut self, steps: &[Step]) -> Result<()> {
        for (at, step) in steps.iter().enumerate() {
            let done = Box::pin(self.step(step)).await;
            done.with_context(|| format!("step {at}, {step:?}"))?;
            self.check()
                .await
                .with_context(|| format!("after step {at}, {step:?}"))?;
        }
        // Everybody hears in the end.
        while !self.open.is_saved() {
            self.save(Fate::Heard).await?;
        }
        ensure!(self.unsaved.is_empty());
        self.check().await?;
        self.catch_up().await
    }
}

/// A number from the environment, for a long run by hand.
fn number(name: &str, otherwise: u64) -> Result<u64> {
    match std::env::var(name) {
        Ok(number) => number
            .parse()
            .with_context(|| format!("{name} is no number")),
        Err(_) => Ok(otherwise),
    }
}

/// Runs the cases of one part. Each has the same steps every time.
///
/// ```text
/// ZETTEL_BODY_FIRST=1000 ZETTEL_BODY_CASES=200 cargo nextest run -p zettel-db --no-capture body::random
/// ```
async fn run(part: u64) -> Result<()> {
    let cases = number("ZETTEL_BODY_CASES", 16)?;
    let first = number("ZETTEL_BODY_FIRST", 0)? + part * cases;
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let mut started = start(&test_db.url()).await?;
    let member = scope(&started.db, &world.a.member, world.a.id).await?;
    let mut tally = BTreeMap::new();
    for case in first..first + cases {
        let mut seed = [0; 32];
        seed[..8].copy_from_slice(&case.to_le_bytes());
        let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &seed);
        let mut runner = TestRunner::new_with_rng(Config::default(), rng);
        let steps = prop::collection::vec(step(), 40).new_tree(&mut runner);
        let steps = steps.map_err(|why| anyhow::anyhow!("{why}"))?.current();
        let parent = ParentRef::Page {
            page_id: pages.root,
        };
        let page = tree.page(parent, &format!("Case {case}")).await?;
        let body = started.db.page_access(&member, page, AccessLevel::View);
        let body = body.await?.body();
        let opened = whole(started.db.open_body(&started.writer, &body).await?)?;
        let seen = Position::new(opened.body.generation, opened.last);
        let mut open = OpenPage::new(opened)?;
        let tab = open.join(member.user_id(), fresh_client())?;
        let mut run = Run {
            test_db: &test_db,
            scope: &member,
            started: &mut started,
            page,
            open,
            tab,
            typed: 0,
            unsaved: VecDeque::new(),
            confirmed: BTreeSet::new(),
            open_ended: BTreeSet::new(),
            seen,
            lost: Lost::No,
            reader: None,
            tally: &mut tally,
        };
        let done = Box::pin(run.steps(&steps)).await;
        done.with_context(|| format!("case {case}: {steps:?}"))?;
    }
    println!("{tally:?}");
    for what in EVERYTHING {
        ensure!(tally.contains_key(what), "too little was tried: {tally:?}");
    }
    started.db.close().await;
    test_db.close().await
}

/// What has to have happened in each part.
const EVERYTHING: [&str; 12] = [
    "caught up",
    "cleaned",
    "crash",
    "locked",
    "not started over",
    "projection",
    "read the document",
    "saved",
    "snapshot",
    "started over",
    "taken over",
    "unclear",
];

/// In parts, so that they run at the same time.
#[tokio::test]
async fn what_was_confirmed_is_there_once_whatever_happens_1() -> Result<()> {
    run(0).await
}

#[tokio::test]
async fn what_was_confirmed_is_there_once_whatever_happens_2() -> Result<()> {
    run(1).await
}

#[tokio::test]
async fn what_was_confirmed_is_there_once_whatever_happens_3() -> Result<()> {
    run(2).await
}

#[tokio::test]
async fn what_was_confirmed_is_there_once_whatever_happens_4() -> Result<()> {
    run(3).await
}
