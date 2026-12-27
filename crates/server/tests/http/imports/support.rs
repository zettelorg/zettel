//! A server that does what there is to do for imports, when a test wants it to.

use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::json;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{
    Import, ImportId, ImportItem, ImportItems, ImportLeft, ImportProblem, ImportReport,
    ImportStatus, PageId, ParentRef, UnlinkedChoice,
};
use zettel_db::Db;
use zettel_db::body::{ServerLock, Writer, start};
use zettel_server::{AppState, Config, Cpu, run_imports};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use crate::support::{Answer, App};

pub(super) struct Stage {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) app: App,
    db: Db,
    writer: Writer,
    state: AppState,
    work: JoinSet<()>,
    stop: CancellationToken,
    _lock: ServerLock,
}

impl Stage {
    /// Nothing is done for imports yet.
    pub(super) async fn at_rest() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let started = start(&test_db.url()).await?;
        let state = AppState::new(started.db.clone(), Config::for_tests());
        Ok(Self {
            test_db,
            world,
            pages,
            app: App::with_state(state.clone()),
            state,
            db: started.db,
            writer: started.writer,
            work: JoinSet::new(),
            stop: CancellationToken::new(),
            _lock: started.lock,
        })
    }

    pub(super) async fn new() -> Result<Self> {
        let mut stage = Self::at_rest().await?;
        stage.work();
        Ok(stage)
    }

    /// Begins to do what there is to do.
    pub(super) fn work(&mut self) {
        self.work_on(Cpu::default());
    }

    pub(super) fn work_on(&mut self, cpu: Cpu) {
        let (state, writer) = (self.state.clone(), self.writer.clone());
        self.work
            .spawn(run_imports(state, writer, cpu, self.stop.clone()));
    }

    pub(super) async fn rest(&mut self) -> Result<()> {
        self.stop.cancel();
        self.stop = CancellationToken::new();
        while let Some(ended) = self.work.join_next().await {
            ended?;
        }
        Ok(())
    }

    pub(super) async fn end(mut self) -> Result<()> {
        self.rest().await?;
        let wrong = self
            .texts("SELECT id::text FROM pages_with_wrong_list")
            .await?;
        assert!(wrong.is_empty(), "{wrong:?}");
        self.db.close().await;
        self.test_db.close().await
    }

    pub(super) async fn call(
        &self,
        who: &Actor,
        method: Method,
        rest: &str,
        body: Option<serde_json::Value>,
    ) -> Result<Answer> {
        let uri = format!("/api/workspaces/{}/imports{rest}", self.world.a.id.0);
        let call = self.app.call(method, &uri).cookie(who);
        match body {
            Some(body) => call.json(body.to_string()).send().await,
            None => call.send().await,
        }
    }

    pub(super) async fn send(&self, who: &Actor, zip: Vec<u8>) -> Result<Answer> {
        let uri = format!(
            "/api/workspaces/{}/imports?name=notes.zip",
            self.world.a.id.0
        );
        let call = self.app.call(Method::POST, &uri).cookie(who);
        call.bytes(zip).send().await
    }

    pub(super) async fn upload(&self, who: &Actor, zip: Vec<u8>) -> Result<ImportId> {
        let answer = self.send(who, zip).await?;
        assert_eq!(answer.status, StatusCode::CREATED);
        let import: Import = answer.json()?;
        // It may be done with that already.
        let is_handed_over = !matches!(import.status, ImportStatus::Uploading);
        assert!(is_handed_over, "{import:?}");
        Ok(import.id)
    }

    pub(super) async fn import(&self, who: &Actor, import: ImportId) -> Result<Import> {
        let rest = format!("/{}", import.0);
        self.call(who, Method::GET, &rest, None).await?.json()
    }

    /// Waits until `sql` counts so many.
    pub(super) async fn comes_to(&self, sql: &'static str, expected: usize) -> Result<()> {
        for _ in 0..2_000 {
            if self.count(sql).await? == expected {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        anyhow::bail!("it never comes to {expected}: {sql}")
    }

    /// Waits until the import does nothing more by itself.
    pub(super) async fn settled(&self, who: &Actor, import: ImportId) -> Result<ImportStatus> {
        for _ in 0..4_000 {
            let status = self.import(who, import).await?.status;
            let is_busy = matches!(
                status,
                ImportStatus::Uploading | ImportStatus::Analysing | ImportStatus::Running { .. }
            );
            if !is_busy {
                return Ok(status);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        anyhow::bail!("the import goes on for ever")
    }

    pub(super) async fn ready(
        &self,
        who: &Actor,
        zip: Vec<u8>,
    ) -> Result<(ImportId, ImportReport)> {
        let import = self.upload(who, zip).await?;
        let status = self.settled(who, import).await?;
        let ImportStatus::Ready { report, .. } = status else {
            anyhow::bail!("{status:?}");
        };
        Ok((import, report))
    }

    /// Why this archive is not imported.
    pub(super) async fn problem(&self, who: &Actor, zip: Vec<u8>) -> Result<ImportProblem> {
        let import = self.upload(who, zip).await?;
        let status = self.settled(who, import).await?;
        let ImportStatus::Failed {
            problem,
            left: ImportLeft::Nothing,
        } = status
        else {
            anyhow::bail!("{status:?}");
        };
        Ok(problem)
    }

    pub(super) async fn start(
        &self,
        who: &Actor,
        import: ImportId,
        parent: ParentRef,
        tags: &[&str],
        unlinked: UnlinkedChoice,
    ) -> Result<Answer> {
        let start = json!({ "parent": parent, "tags": tags, "unlinked_attachments": unlinked });
        let rest = format!("/{}/start", import.0);
        self.call(who, Method::POST, &rest, Some(start)).await
    }

    /// Starts an import, and returns the page that everything goes under.
    pub(super) async fn started(
        &self,
        who: &Actor,
        import: ImportId,
        parent: ParentRef,
    ) -> Result<PageId> {
        let choice = UnlinkedChoice::Append;
        let started = self.start(who, import, parent, &[], choice).await?;
        let status = started.json::<Import>()?.status;
        let ImportStatus::Running { root_page_id, .. } = status else {
            anyhow::bail!("{status:?}");
        };
        Ok(root_page_id)
    }

    pub(super) async fn items(
        &self,
        who: &Actor,
        import: ImportId,
        query: &str,
    ) -> Result<Vec<ImportItem>> {
        let rest = format!("/{}/items{query}", import.0);
        let part: ImportItems = self.call(who, Method::GET, &rest, None).await?.json()?;
        Ok(part.items)
    }

    pub(super) async fn texts(&self, sql: &'static str) -> Result<Vec<String>> {
        let rows = self.test_db.texts(sql, &[]).await?;
        Ok(rows.into_iter().flatten().collect())
    }

    pub(super) async fn count(&self, sql: &'static str) -> Result<usize> {
        let rows = self.texts(sql).await?;
        rows.first()
            .context("no rows")?
            .parse()
            .context("no number")
    }
}
