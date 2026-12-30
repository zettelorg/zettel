//! Over TCP, against the whole application. Only its commits come from the test: so a test can announce
//! anything, and it can hold a socket back between the upgrade and its first step.

mod ends;
mod sharing;
mod slow;
mod stalled;

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use axum::http::{HeaderName, header};
use tokio::net::TcpSocket;
use tokio::sync::{Semaphore, broadcast};
use tokio::task::JoinSet;
use uuid::Uuid;
use zettel_api::PageId;
use zettel_db::{AccountSignal, Committed, PageSet, Readers, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};
use zettel_test_support::socket::{self, Client, Heard};

use super::*;
use crate::events::EventSockets;
use crate::events::limits::LOADS_PER_WORKSPACE;
use crate::http::lines::Turn;
use crate::{AppState, Config};

/// Something about access. Everybody looks again, whoever it names.
const ACCESS_CHANGED: WorkspaceSignal = WorkspaceSignal::AccessChanged(Readers::Everyone);

const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// Plenty for a client that reads.
const ROOMY: u32 = 64 * 1024;

/// What the handler asks for in a test.
#[derive(Debug, Clone)]
pub(crate) struct Hooks {
    /// Announces instead of the database.
    pub(in crate::events) commits: broadcast::Sender<Arc<Committed>>,
    /// One permit for every socket that has been upgraded.
    upgraded: Arc<Semaphore>,
    /// Each socket takes one before it does anything.
    may_start: Arc<Semaphore>,
}

impl Hooks {
    pub(in crate::events) async fn hold_back(&self) {
        self.upgraded.add_permits(1);
        // An error would only mean that nobody is held back.
        let _started = self.may_start.acquire().await;
    }
}

/// Holds a table until the door of the test opens.
macro_rules! hold {
    ($table:literal) => {
        concat!(
            "DO $$ BEGIN LOCK TABLE ",
            $table,
            "; PERFORM wait_at_door(); END $$"
        )
    };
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
        Self::with_pace(Pace::default()).await
    }

    async fn with_pace(pace: Pace) -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        // As the server connects, with as many connections and the same time limits.
        let db = zettel_db::connect_to_change(&test_db.url()).await?;
        let hooks = Hooks {
            commits: broadcast::Sender::new(1024),
            upgraded: Arc::new(Semaphore::new(0)),
            may_start: Arc::new(Semaphore::new(1000)),
        };
        let sockets = EventSockets {
            pace,
            hooks: Some(hooks.clone()),
            ..EventSockets::default()
        };
        let state = AppState::new(db, Config::for_tests()).with_event_sockets(sockets);
        let app = crate::router(state.clone());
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
        // What a browser says of a page of this server.
        let headers = [header, (SEC_FETCH_SITE, "same-origin")];
        let (server, workspace) = (self.address, self.world.a.id);
        socket::open(server, workspace, &headers, receive_buffer)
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

    /// Keeps everybody from reading `table` until `work` calls [`Rig::release`].
    async fn while_locked<T>(
        &self,
        table: &str,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        // `DO` takes no values.
        let hold = match table {
            "access_lists" => hold!("access_lists"),
            "sessions" => hold!("sessions"),
            other => anyhow::bail!("nobody locks {other} yet"),
        };
        self.test_db.shut_door().await?;
        let work = async {
            self.test_db.until_at_door(1).await?;
            work.await
        };
        let (_, done) = tokio::try_join!(self.test_db.run(hold, &[]), work)?;
        Ok(done)
    }

    async fn release(&self) -> Result<()> {
        self.test_db.open_door().await
    }

    /// How many transactions hold (`granted` is "true") or want a lock on a table that keeps others out,
    /// or that others keep out.
    async fn locks(&self, table: &str, granted: &str) -> Result<usize> {
        let sql = "SELECT pid::text FROM pg_locks
                    WHERE relation = $1::regclass AND granted = $2::bool
                      AND (NOT granted OR mode = 'AccessExclusiveLock')";
        Ok(self.test_db.texts(sql, &[table, granted]).await?.len())
    }

    async fn until_locks(&self, table: &str, granted: &str, count: usize) -> Result<()> {
        zettel_test_support::until_seen("the locks are there", async || {
            let now = self.locks(table, granted).await?;
            Ok(if now >= count {
                zettel_test_support::Seen::Yes(())
            } else {
                zettel_test_support::Seen::NotYet(format!("{now} of {count} on {table}"))
            })
        })
        .await
    }

    /// Waits until every socket has taken all that was announced. Each has then gone on with it as far as it can
    /// without waiting: a socket takes an announcement and acts on it in one go, and the test and the server share
    /// one thread. Not while a socket is held back before its first step: that one takes nothing.
    async fn heard(&self) -> Result<()> {
        zettel_test_support::until("every socket has heard what was announced", async || {
            Ok(self.hooks.commits.is_empty())
        })
        .await
    }

    /// How many sockets the server has: each listens to what is announced until it ends.
    fn sockets(&self) -> usize {
        self.hooks.commits.receiver_count()
    }

    /// How many sockets have their turn to ask the database.
    fn asking(&self) -> usize {
        self.state.event_sockets().limits.asking()
    }

    /// How many sockets have their turn to ask the database or wait for one, where all are of workspace A.
    fn in_line(&self) -> usize {
        let limits = &self.state.event_sockets().limits;
        limits.in_line(self.world.a.id, self.sockets())
    }

    /// Nobody in workspace A gets to ask the database until this is dropped.
    async fn busy(&self) -> Result<Vec<Turn>> {
        let mut turns = Vec::new();
        for _ in 0..LOADS_PER_WORKSPACE {
            let loads = self.state.event_sockets().limits.loads(self.world.a.id);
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
        self.state.db().close().await;
        self.test_db.close().await
    }
}
