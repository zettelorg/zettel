//! What the tests of this folder have in common.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{PageId, SearchResponse, WorkspaceId};
use zettel_db::{ClientInfo, Db, Scope, SecretHash, SessionSecret};
use zettel_index::Index;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Bodies, PageWorld, Tree, World, paragraph};

use super::desk::{Desk, Open};
use super::flow;
use super::service::Search;
use super::shared::{PATIENCE, Patience};
use crate::app_error::AppError;
use crate::collab::Jobs;
use crate::{AppState, Config, Cpu};

/// Two workspaces with pages in the first, and a server that searches.
pub(super) struct Stage {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) state: AppState,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        Self::with(None, PATIENCE).await
    }

    /// With indexes in a folder, if there is one.
    pub(super) async fn with(cache: Option<&Path>, patience: Patience) -> Result<Self> {
        Self::counting(cache, patience, None).await
    }

    /// The same on a server that has so much memory for all jobs.
    pub(super) async fn counting(
        cache: Option<&Path>,
        patience: Patience,
        memory: Option<Jobs>,
    ) -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let state = state(&test_db, memory, (cache, patience));
        Ok(Self {
            test_db,
            world,
            pages,
            state,
        })
    }

    /// Another server on the same database, once this one has stopped.
    pub(super) async fn restart(&mut self, cache: Option<&Path>) {
        self.state.search().stop().await;
        self.state = state(&self.test_db, None, (cache, PATIENCE));
    }

    pub(super) fn db(&self) -> &Db {
        self.state.db()
    }

    pub(super) fn search(&self) -> &Search {
        self.state.search()
    }

    pub(super) fn workspace(&self) -> WorkspaceId {
        self.world.a.id
    }

    pub(super) async fn scope(&self, who: &Actor) -> Result<Scope> {
        let secret = SessionSecret::parse(&who.session_token).context("not a secret")?;
        let caller = self
            .db()
            .principal_by_session(&SecretHash::of(&secret), ClientInfo::default())
            .await?;
        let caller = caller.context("not signed in")?.into();
        Ok(self.db().enter(&caller, self.workspace()).await?)
    }

    pub(super) async fn page(&self, title: &str, lines: &[&str]) -> Result<PageId> {
        let tree = Tree::new(&self.test_db, &self.world.a);
        let page = tree.page(self.pages.team.top(), title).await?;
        let blocks: Vec<_> = lines.iter().map(|line| paragraph(line)).collect();
        let bodies = Bodies::new(&self.test_db, &self.world.a).await?;
        bodies.write(page, &blocks).await?;
        Ok(page)
    }

    /// Many pages at once, called `<title> <number>`, with this text on each.
    pub(super) async fn many(&self, count: usize, title: &str, text: &str) -> Result<()> {
        // The projection only needs a server that has written it.
        Bodies::new(&self.test_db, &self.world.a).await?;
        let (workspace, count) = (self.workspace().0.to_string(), count.to_string());
        let list = self.pages.team.list.0.to_string();
        let values = [&*workspace, &*count, title, text, &*list];
        let made = self.test_db.run(
            "WITH made AS (
               INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
               SELECT $1::uuid, uuidv7(), l.space_id, 'b' || lpad(to_hex(n), 5, '0') || 'z', l.id, $3 || ' ' || n
                 FROM access_lists l, generate_series(1, $2::int) AS n
                WHERE l.id = $5::uuid
               RETURNING workspace_id, id
             ) INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer,
                                            projector_version, blocks, search_text)
               SELECT workspace_id, id, 1, 1, w.epoch, 3, '[]', $4 FROM made, server_writer w",
            &values,
        );
        ensure!(made.await?.to_string() == count, "not all were made");
        Ok(())
    }

    pub(super) async fn ask(&self, who: &Scope, search: Value) -> Result<SearchResponse, AppError> {
        let request = serde_json::from_value(search)
            .map_err(|error| AppError::Internal(anyhow::Error::from(error)))?;
        flow::search(&self.state, who, request).await
    }

    pub(super) async fn titles(&self, who: &Scope, text: &str) -> Result<Vec<String>> {
        let found = self.ask(who, query(text)).await?.hits.into_iter();
        Ok(found.map(|hit| hit.page.title.into()).collect())
    }

    /// Waits until the index has every page, as far as its keeper knows.
    pub(super) async fn settle(&self) -> Result<()> {
        let desk = self.search().desk(self.workspace());
        for _ in 0..600 {
            if self.lacks().await? == 0 {
                desk.whole().await.ok().context("it was closed")?;
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        anyhow::bail!("the index still lacks {}", self.lacks().await?)
    }

    /// The index as the member gets it.
    pub(super) async fn open(&self) -> Result<(Arc<Desk>, Open)> {
        let member = self.scope(&self.world.a.member).await?;
        let lists = self.db().readable_lists(&member).await?;
        Ok(self.search().open(self.workspace(), &lists).await?)
    }

    /// In how many pages the index differs from the database.
    pub(super) async fn lacks(&self) -> Result<usize> {
        let (_, open) = self.open().await?;
        self.lacks_in(&open.index).await
    }

    /// The same for this index. It counts for itself: how a keeper compares is what is tested.
    pub(super) async fn lacks_in(&self, index: &Index) -> Result<usize> {
        let live = "SELECT id || ' ' || search_version FROM pages
                     WHERE workspace_id = $1::uuid AND trashed_at IS NULL";
        let workspace = self.workspace().0.to_string();
        let live = self.test_db.texts(live, &[&workspace]).await?;
        let live: HashSet<String> = live.into_iter().flatten().collect();
        let known = index.stored()?.into_iter();
        let known = known.map(|it| format!("{} {}", it.page.0, it.version.0));
        let known: HashSet<String> = known.collect();
        let pages = live.symmetric_difference(&known);
        let pages: HashSet<_> = pages.filter_map(|row| row.split(' ').next()).collect();
        Ok(pages.len())
    }

    pub(super) async fn close(self) -> Result<()> {
        self.state.search().stop().await;
        self.test_db.close().await
    }
}

fn state(
    test_db: &TestDb,
    memory: Option<Jobs>,
    (cache, patience): (Option<&Path>, Patience),
) -> AppState {
    let db = Db::from_pool(test_db.pool().clone());
    let cache = cache.map(Path::to_owned);
    let search = Search::with(db.clone(), Cpu::default(), memory, (cache, patience));
    AppState::new(db, Config::for_tests()).with_search(search)
}

/// In a title or in a line of a text: nobody can read a page with it into an index.
pub(super) const POISON: &str = "poison";

pub(super) fn trip(title: &str, body: &[zettel_text::Block<'_>]) {
    let is_there = title.contains(POISON) || body.iter().any(|line| line.text.contains(POISON));
    assert!(!is_there, "as the test wants it");
}

pub(super) fn query(text: &str) -> Value {
    json!({ "text": text, "typing": "complete", "filters": [], "sort": "best", "after": null })
}
