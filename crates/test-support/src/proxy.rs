//! What a network does to a connection: it goes silent, or it breaks, and Postgres notices later or never.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Context as _;
use sqlx::ConnectOptions as _;
use sqlx::postgres::PgConnectOptions;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

use crate::TestDb;

/// Forwards connections to the database of a test.
#[derive(Debug)]
pub struct Proxy {
    options: PgConnectOptions,
    connections: Arc<Mutex<Connections>>,
    _accept: JoinSet<()>,
}

/// Those that were made so far.
#[derive(Debug, Default)]
struct Connections {
    silent: Vec<Arc<AtomicBool>>,
    running: JoinSet<()>,
}

impl Proxy {
    /// Listens on a port of its own.
    ///
    /// # Errors
    ///
    /// Fails if there is no port, or the address of Postgres is not known.
    pub async fn start(db: &TestDb) -> anyhow::Result<Self> {
        let options = PgConnectOptions::clone(&db.pool().connect_options());
        let server = tokio::net::lookup_host((options.get_host(), options.get_port()))
            .await?
            .next()
            .context("no address")?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let connections = Arc::<Mutex<Connections>>::default();
        let mut accept = JoinSet::new();
        accept.spawn({
            let connections = Arc::clone(&connections);
            async move {
                while let Ok((client, _)) = listener.accept().await {
                    let muted = Arc::new(AtomicBool::new(false));
                    let mut connections = lock(&connections);
                    connections.silent.push(Arc::clone(&muted));
                    connections.running.spawn(forward(client, server, muted));
                }
            }
        });
        Ok(Self {
            options: options.host(&address.ip().to_string()).port(address.port()),
            connections,
            _accept: accept,
        })
    }

    /// How to connect through it.
    #[must_use]
    pub fn options(&self) -> PgConnectOptions {
        self.options.clone()
    }

    #[must_use]
    pub fn url(&self) -> String {
        self.options.to_url_lossy().to_string()
    }

    /// No answer comes through any more on the connections there are. New ones work.
    pub fn silence(&self) {
        for muted in &lock(&self.connections).silent {
            muted.store(true, Ordering::SeqCst);
        }
    }

    /// Breaks the connections there are. Postgres notices when it next looks at them, so what it is doing
    /// at the moment it still does.
    pub fn cut(&self) {
        lock(&self.connections).running.abort_all();
    }
}

fn lock(connections: &Mutex<Connections>) -> MutexGuard<'_, Connections> {
    connections.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn forward(client: TcpStream, server: SocketAddr, muted: Arc<AtomicBool>) {
    let Ok(server) = TcpStream::connect(server).await else {
        return;
    };
    let (mut from_client, mut to_client) = client.into_split();
    let (mut from_server, mut to_server) = server.into_split();
    let up = async {
        let _ = tokio::io::copy(&mut from_client, &mut to_server).await;
        let _ = to_server.shutdown().await;
    };
    let down = async {
        let mut buffer = [0; 4096];
        while let Ok(read @ 1..) = from_server.read(&mut buffer).await {
            let passes = !muted.load(Ordering::SeqCst);
            if passes && to_client.write_all(&buffer[..read]).await.is_err() {
                return;
            }
        }
        let _ = to_client.shutdown().await;
    };
    tokio::join!(up, down);
}
