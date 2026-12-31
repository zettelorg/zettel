//! A server with open pages, for tests that look at what no request shows.

use anyhow::{Context as _, Result};
use zettel_db::body::{ServerLock, Started};
use zettel_db::{ClientInfo, Principal, Scope, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use crate::collab::{Collab, WriterDb};
use crate::{AppState, Config, Cpu, Memory};

pub(crate) struct Stage {
    pub(crate) test_db: TestDb,
    pub(crate) world: World,
    pub(crate) pages: PageWorld,
    pub(crate) state: AppState,
    /// Of the member, who can edit most pages.
    pub(crate) scope: Scope,
    pub(super) caller: Principal,
    lock: ServerLock,
}

impl Stage {
    pub(crate) async fn new() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let Started { db, lock, writer } = zettel_db::body::start(&test_db.url()).await?;
        let collab = Collab::new(
            WriterDb::new(db.clone(), writer),
            Cpu::default(),
            Memory::from_mib(1024),
        );
        let state = AppState::new(db, Config::for_tests()).with_collab(collab);
        let (caller, scope) = enter(&state, &world, &world.a.member).await?;
        Ok(Self {
            test_db,
            world,
            pages,
            state,
            scope,
            caller,
            lock,
        })
    }

    /// Of somebody else in the same workspace.
    pub(crate) async fn scope_of(&self, who: &Actor) -> Result<Scope> {
        Ok(enter(&self.state, &self.world, who).await?.1)
    }

    pub(crate) async fn close(self) -> Result<()> {
        self.state.collab().stop().await;
        self.state.db().close().await;
        drop(self.lock);
        self.test_db.close().await
    }
}

async fn enter(state: &AppState, world: &World, who: &Actor) -> Result<(Principal, Scope)> {
    let secret = SessionSecret::parse(&who.session_token).context("no secret")?;
    let secret = SecretHash::of(&secret);
    let caller = state
        .db()
        .principal_by_session(&secret, ClientInfo::default());
    let caller = caller.await?.context("not signed in")?.into();
    let scope = state.db().enter(&caller, world.a.id).await?;
    Ok((caller, scope))
}
