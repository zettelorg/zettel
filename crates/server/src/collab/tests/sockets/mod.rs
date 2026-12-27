//! The sockets of pages, over TCP and against the whole application: a server with people and pages, and
//! only the store of the bodies is not real.

mod access;
mod crowds;
mod fairness;
mod greedy;
mod import;
mod joining;
mod patience;
mod slow;

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Result;
use axum::http::header;
use reqwest::Method;
use serde_json::Value;
use tokio::net::TcpSocket;
use tokio::task::JoinSet;
use zettel_api::PageId;
use zettel_test_support::fixtures::{Actor, PageWorld, World};
use zettel_test_support::page_client::Address;
use zettel_test_support::{Browser, PageClient, TestDb};

use super::page::Page;
use super::rig::ms;
use super::store::FakeStore;
use crate::collab::Setup;
use crate::collab::socket::PagePace;
use crate::http::Pace;
use crate::{AppState, Collab, Config, Cpu, Memory};

/// A small server.
pub(super) const MEMORY: Memory = Memory::from_mib(1024);

pub(super) struct Rig {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) store: FakeStore,
    pub(super) state: AppState,
    server: SocketAddr,
    http: reqwest::Client,
    _serving: JoinSet<std::io::Result<()>>,
}

/// A server that waits for its clients as long as they need, so that no test depends on how fast a machine is.
/// Whoever is still kept waiting there waits for ever, and the test fails.
pub(super) fn patient() -> Setup {
    let for_ever = Duration::from_hours(1);
    let open = Pace {
        silence: for_ever,
        ..Pace::default()
    };
    let pace = PagePace {
        open,
        first_frame: for_ever,
        stalled: for_ever,
    };
    let setup = Setup::new(MEMORY);
    Setup { pace, ..setup }
}

/// The application on a port of its own.
async fn serve(state: AppState) -> Result<(SocketAddr, JoinSet<std::io::Result<()>>)> {
    let socket = TcpSocket::new_v4()?;
    // Little, so that a client that does not read is noticed soon.
    socket.set_send_buffer_size(32 * 1024)?;
    socket.bind(([127, 0, 0, 1], 0).into())?;
    let listener = socket.listen(1024)?;
    let server = listener.local_addr()?;
    let app = crate::router(state);
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    let mut serving = JoinSet::new();
    serving.spawn(async move { axum::serve(listener, app).await });
    Ok((server, serving))
}

impl Rig {
    pub(super) async fn new() -> Result<Self> {
        Self::with(patient()).await
    }

    pub(super) async fn with(setup: Setup) -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        Self::start(test_db, world, pages, FakeStore::new(), setup).await
    }

    /// The next server on the same database, after this one has stopped.
    pub(super) async fn restart(self) -> Result<Self> {
        self.restart_with(patient()).await
    }

    pub(super) async fn restart_with(self, setup: Setup) -> Result<Self> {
        self.state.collab().stop().await;
        self.state.db().close().await;
        let store = self.store.next_server();
        let start = Self::start(self.test_db, self.world, self.pages, store, setup);
        Box::pin(start).await
    }

    async fn start(
        test_db: TestDb,
        world: World,
        pages: PageWorld,
        store: FakeStore,
        setup: Setup,
    ) -> Result<Self> {
        // As the server connects, with as many connections and the same time limits.
        let db = zettel_db::connect_and_migrate(&test_db.url()).await?;
        let collab = Collab::with(store.clone(), Cpu::default(), setup);
        let state = AppState::new(db, Config::for_tests()).with_collab(collab);
        let (server, serving) = serve(state.clone()).await?;
        Ok(Self {
            test_db,
            world,
            pages,
            store,
            state,
            server,
            http: reqwest::Client::new(),
            _serving: serving,
        })
    }

    pub(super) fn at(&self, page: PageId) -> Address {
        Address {
            server: self.server,
            workspace: self.world.a.id,
            page,
        }
    }

    /// Somebody opens a page, and is told that they may read it, or more.
    pub(super) async fn open(
        &self,
        page: PageId,
        actor: &Actor,
        client: u32,
    ) -> Result<PageClient> {
        PageClient::open(self.at(page), actor, Browser::new(client)?).await
    }

    /// Asks for something in workspace A, as somebody at a browser.
    pub(super) async fn send(
        &self,
        actor: &Actor,
        method: Method,
        rest: &str,
        body: Value,
    ) -> Result<()> {
        let path = format!("/api/workspaces/{}{rest}", self.world.a.id.0);
        self.send_to(actor, method, &path, body).await
    }

    pub(super) async fn send_to(
        &self,
        actor: &Actor,
        method: Method,
        path: &str,
        body: Value,
    ) -> Result<()> {
        let request = self
            .http
            .request(method, format!("http://{}{path}", self.server));
        let answer = request
            .header(header::COOKIE, actor.cookie())
            .header("sec-fetch-site", "same-origin")
            .json(&body)
            .send()
            .await?;
        let status = answer.status();
        anyhow::ensure!(
            status.is_success(),
            "{path}: {status} {}",
            answer.text().await?
        );
        Ok(())
    }

    /// What the store has of a page.
    pub(super) fn stored<T>(&self, page: PageId, look: impl FnOnce(&mut Page) -> T) -> T {
        self.store.page(page, look)
    }

    pub(super) async fn stop(self) -> Result<()> {
        self.state.collab().stop().await;
        self.state.db().close().await;
        self.test_db.close().await
    }
}
