//! A server that may write bodies, and what its rooms would do.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use zettel_api::{AccessLevel, BodyPoint, PageId, UserId};
use zettel_collab::{Batch, Generation, OpenBody, Position, SaveResult};
use zettel_db::body::{BodyRef, Opened, ReadBody, Started, Writer, start};
use zettel_db::{Db, Scope};
use zettel_doc::engine::ClientId;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};
use zettel_test_support::open_page::{OpenPage, Tab, lines};

use crate::support::scope;

/// The first server of a database with a workspace full of pages.
pub(super) struct Server {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) bodies: BodyWorld,
    /// The member, who can open most pages.
    pub(super) scope: Scope,
    pub(super) started: Started,
}

impl Server {
    pub(super) async fn start() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let bodies = BodyWorld::create(&test_db, &world.a, &pages).await?;
        let started = start(&test_db.url()).await?;
        Ok(Self {
            scope: scope(&started.db, &world.a.member, world.a.id).await?,
            test_db,
            world,
            pages,
            bodies,
            started,
        })
    }

    pub(super) fn db(&self) -> &Db {
        &self.started.db
    }

    pub(super) fn writer(&self) -> &Writer {
        &self.started.writer
    }

    pub(super) async fn close(self) -> Result<()> {
        self.started.db.close().await;
        self.test_db.close().await
    }

    pub(super) async fn body(&self, page: PageId) -> Result<BodyRef> {
        Ok(self
            .db()
            .page_access(&self.scope, page, AccessLevel::View)
            .await?
            .body())
    }

    /// Reads a page for its room.
    pub(super) async fn read_for_room(&self, page: PageId) -> Result<OpenBody> {
        let body = self.body(page).await?;
        whole(self.db().open_body(self.writer(), &body).await?)
    }

    /// Opens a page with its room.
    pub(super) async fn open(&self, page: PageId) -> Result<OpenPage> {
        OpenPage::new(self.read_for_room(page).await?)
    }

    /// Opens a page, and the member has it in a browser.
    pub(super) async fn typist(&self, page: PageId, client: u32) -> Result<(OpenPage, Tab)> {
        let mut open = self.open(page).await?;
        let tab = open.join(self.member(), client)?;
        Ok((open, tab))
    }

    pub(super) fn member(&self) -> UserId {
        self.world.a.member.id
    }

    pub(super) async fn read(&self, page: PageId) -> Result<ReadBody> {
        let body = self.body(page).await?;
        whole(self.db().read_body(&body).await?)
    }

    /// What is on the page, a line for each block.
    pub(super) async fn lines(&self, page: PageId) -> Result<Vec<String>> {
        lines(&self.read(page).await?.content)
    }

    pub(super) async fn save(&self, batches: &[&Arc<Batch>]) -> Result<Vec<SaveResult>> {
        let batches: Vec<_> = batches.iter().map(|batch| Arc::clone(batch)).collect();
        let outcomes = self.db().save_bodies(self.writer(), &batches).await?;
        assert_eq!(outcomes.len(), batches.len());
        Ok(outcomes.iter().map(|outcome| outcome.result()).collect())
    }

    /// Saves everything that was typed on a page.
    pub(super) async fn save_all(&self, page: &mut OpenPage) -> Result<()> {
        while let Some(batch) = page.batch() {
            let outcomes = self.db().save_bodies(self.writer(), &[batch]).await?;
            for outcome in outcomes {
                assert_eq!(outcome.result(), SaveResult::Saved);
                page.ended(outcome);
            }
        }
        assert!(page.is_saved());
        Ok(())
    }

    /// Types lines on a page and saves each by itself, the last of them at the top. The room is gone
    /// afterwards.
    pub(super) async fn write(&self, page: PageId, typed: &[&str]) -> Result<()> {
        let (mut open, mut tab) = self.typist(page, fresh_client()).await?;
        for line in typed {
            open.type_line(&mut tab, line)?;
            self.save_all(&mut open).await?;
        }
        Ok(())
    }

    /// Entries of the log of a page, `(generation, seq)`.
    pub(super) async fn log(&self, page: PageId) -> Result<Vec<(i32, i64)>> {
        let rows = sqlx::query_as(
            "SELECT generation, seq FROM page_doc_update WHERE page_id = $1 ORDER BY 1, 2",
        );
        Ok(rows.bind(page.0).fetch_all(self.test_db.pool()).await?)
    }

    /// Waits until a session waits for a lock that another one has.
    pub(super) async fn until_somebody_waits(&self) -> Result<()> {
        let waiting = "SELECT 1 FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event_type = 'Lock'";
        while self.test_db.run(waiting, &[]).await? == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok(())
    }

    /// Runs a statement about one page, which has to change something.
    pub(super) async fn run(&self, sql: &'static str, page: PageId) -> Result<()> {
        let done = sqlx::query(sql).bind(page.0).execute(self.test_db.pool());
        assert!(done.await?.rows_affected() > 0, "{sql}");
        Ok(())
    }
}

/// The generation of a page's first document.
pub(super) const FIRST: Generation = Generation::new(1);

/// An id that no other tab has.
pub(super) fn fresh_client() -> u32 {
    let id = ClientId::random().get() % u64::from(u32::MAX);
    u32::try_from(id).unwrap_or_default()
}

pub(super) fn whole<T>(opened: Opened<T>) -> Result<T> {
    match opened {
        Opened::Body(body) => Ok(body),
        Opened::Damaged(damaged) => bail!("it is damaged: {damaged:?}"),
        Opened::Gone => bail!("it is gone"),
    }
}

/// Where a body ends.
pub(super) fn end(read: &ReadBody) -> Position {
    Position::new(read.body.generation, read.last)
}

pub(super) fn point(read: &ReadBody) -> BodyPoint {
    end(read).into()
}

/// The next batch of a page on which something was typed.
pub(super) fn batch(page: &OpenPage) -> Result<Arc<Batch>> {
    page.batch().context("nothing to save")
}
