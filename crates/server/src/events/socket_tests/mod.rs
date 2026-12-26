//! Over TCP, against a server that takes its commits from the test: so a test can announce anything, and
//! hold a socket back between the upgrade and the subscription.

mod ends;
mod sharing;
mod slow;

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderName, header};
use axum::response::Response;
use axum::routing::get;
use axum::{Extension, Router};
use tokio::net::TcpSocket;
use tokio::sync::{Semaphore, broadcast};
use tokio::task::JoinSet;
use uuid::Uuid;
use zettel_api::PageId;
use zettel_db::{AccountSignal, Committed, Db, PageSet, Readers, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use super::*;
use crate::auth::{AnyMember, Caller, PageScoped};
use crate::events::feed::Listener;
use crate::events::limited;
use crate::events::limits::{LOADS_PER_WORKSPACE, Turn};
use crate::events::test_client::{self, Client, Heard};
use crate::{AppState, Config};

/// Something about access. Everybody looks again, whoever it names.
const ACCESS_CHANGED: WorkspaceSignal = WorkspaceSignal::AccessChanged(Readers::Everyone);

/// Plenty for a client that reads.
const ROOMY: u32 = 64 * 1024;

#[derive(Debug, Clone)]
struct Hooks {
    commits: broadcast::Sender<Arc<Committed>>,
    pace: Pace,
    /// One permit for every socket that has been upgraded.
    upgraded: Arc<Semaphore>,
    /// Each socket takes one before it subscribes.
    may_start: Arc<Semaphore>,
}

async fn watch(
    State(state): State<AppState>,
    Extension(hooks): Extension<Hooks>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Caller(caller): Caller,
    upgrade: WebSocketUpgrade,
) -> Response {
    limited(upgrade).on_upgrade(async move |socket| {
        hooks.upgraded.add_permits(1);
        let _started = hooks.may_start.acquire().await;
        let watcher = Watcher {
            db: state.db().clone(),
            listener: Listener {
                caller,
                workspace: scope.workspace_id(),
            },
            commits: hooks.commits.subscribe(),
            loads: state.socket_limits().loads(scope.workspace_id()),
        };
        serve(socket, watcher, hooks.pace, state.shutdown()).await;
    })
}

struct Rig {
    test_db: TestDb,
    world: World,
    pages: PageWorld,
    state: AppState,
    hooks: Hooks,
    address: SocketAddr,
    _server: JoinSet<std::io::Result<()>>,
}

impl Rig {
    async fn new() -> Result<Self> {
        Self::with_pace(Pace::DEFAULT).await
    }

    async fn with_pace(pace: Pace) -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let state = AppState::new(Db::from_pool(test_db.pool().clone()), Config::for_tests());
        let hooks = Hooks {
            commits: broadcast::Sender::new(1024),
            pace,
            upgraded: Arc::new(Semaphore::new(0)),
            may_start: Arc::new(Semaphore::new(1000)),
        };
        let app = Router::new()
            .route("/api/workspaces/{workspace_id}/events", get(watch))
            .layer(Extension(hooks.clone()))
            .with_state(state.clone());
        let socket = TcpSocket::new_v4()?;
        // Little, so that a client that does not read is noticed soon.
        socket.set_send_buffer_size(4096)?;
        socket.bind(([127, 0, 0, 1], 0).into())?;
        let listener = socket.listen(64)?;
        let address = listener.local_addr()?;
        let mut server = JoinSet::new();
        server.spawn(async move { axum::serve(listener, app).await });
        Ok(Self {
            test_db,
            world,
            pages,
            state,
            hooks,
            address,
            _server: server,
        })
    }

    async fn open(&self, header: (HeaderName, &str), receive_buffer: u32) -> Result<Client> {
        let (server, workspace) = (self.address, self.world.a.id);
        test_client::open(server, workspace, &[header], receive_buffer)
            .await?
            .ok()
            .context("it was refused")
    }

    /// A client that has heard nothing yet.
    async fn connect(&self, actor: &Actor) -> Result<Client> {
        self.open((header::COOKIE, &actor.cookie()), ROOMY).await
    }

    /// A client that is told what happens from now on.
    async fn ready(&self, actor: &Actor) -> Result<Client> {
        let mut client = self.connect(actor).await?;
        client.hears(WorkspaceEvent::Ready).await?;
        Ok(client)
    }

    /// Announces what was changed in workspace A.
    fn announce(&self, signals: Vec<WorkspaceSignal>) {
        let id = self.world.a.id;
        self.announce_all(Committed::Workspace { id, signals });
    }

    fn announce_all(&self, committed: Committed) {
        // An error only means that nobody listens.
        let _ = self.hooks.commits.send(Arc::new(committed));
    }

    /// Runs a statement that has to change one row.
    async fn change(&self, sql: &'static str, ids: &[Uuid]) -> Result<()> {
        let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert_eq!(self.test_db.run(sql, &ids).await?, 1, "{sql}");
        Ok(())
    }

    /// Waits until `count` transactions hold (`granted` is "true") or want a lock on the access lists.
    async fn until_list_locks(&self, granted: &str, count: usize) -> Result<()> {
        let sql = "SELECT pid::text FROM pg_locks
                    WHERE relation = 'access_lists'::regclass AND granted = $1::bool";
        while self.test_db.texts(sql, &[granted]).await?.len() < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok(())
    }

    /// Nobody in workspace A gets to ask the database until this is dropped.
    async fn busy(&self) -> Result<Vec<Turn>> {
        let mut turns = Vec::new();
        for _ in 0..LOADS_PER_WORKSPACE {
            let loads = self.state.socket_limits().loads(self.world.a.id);
            turns.push(loads.turn().await?);
        }
        Ok(turns)
    }

    async fn sign_out(&self, actor: &Actor) -> Result<()> {
        let sql = "DELETE FROM sessions WHERE id = $1::uuid";
        self.change(sql, &[actor.session.0]).await
    }

    async fn remove(&self, actor: &Actor) -> Result<()> {
        let sql = "DELETE FROM memberships WHERE user_id = $1::uuid AND workspace_id = $2::uuid";
        self.change(sql, &[actor.id.0, self.world.a.id.0]).await
    }

    async fn close(self) -> Result<()> {
        self.state.shutdown().cancel();
        self.test_db.close().await
    }
}

impl Client {
    async fn hears(&mut self, expected: WorkspaceEvent) -> Result<()> {
        assert_eq!(self.next().await?, Heard::Event(expected));
        Ok(())
    }

    /// Fails if there is an event before the end.
    async fn ends_with(&mut self, code: u16) -> Result<()> {
        assert_eq!(self.next().await?, Heard::Closed(code));
        Ok(())
    }
}
