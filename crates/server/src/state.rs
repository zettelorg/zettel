//! What every handler can reach.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_db::Db;

use crate::auth::{PasswordHasher, SessionCookie};
use crate::config::Config;
use crate::http::Limits;

/// Everything a handler can reach. Cheap to clone, and clones share everything.
#[derive(Debug, Clone)]
pub struct AppState {
    db: Db,
    config: Arc<Config>,
    hasher: PasswordHasher,
    limits: Arc<Limits>,
    shutdown: CancellationToken,
    sockets: TaskTracker,
}

impl AppState {
    #[must_use]
    pub fn new(db: Db, config: Config) -> Self {
        Self {
            db,
            config: Arc::new(config),
            hasher: PasswordHasher::default(),
            limits: Arc::default(),
            shutdown: CancellationToken::new(),
            sockets: TaskTracker::new(),
        }
    }

    /// The same with another hasher.
    #[must_use]
    pub fn with_hasher(self, hasher: PasswordHasher) -> Self {
        Self { hasher, ..self }
    }

    /// The database handle.
    #[must_use]
    pub fn db(&self) -> &Db {
        &self.db
    }

    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    #[must_use]
    pub fn hasher(&self) -> &PasswordHasher {
        &self.hasher
    }

    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Cancelled when the server begins to stop. A request that would otherwise never end must
    /// watch it.
    #[must_use]
    pub fn shutdown(&self) -> &CancellationToken {
        &self.shutdown
    }

    /// Tasks that serve upgraded connections, which axum does not wait for.
    #[must_use]
    pub fn sockets(&self) -> &TaskTracker {
        &self.sockets
    }

    /// How this server writes and reads its session cookie.
    #[must_use]
    pub fn session_cookie(&self) -> SessionCookie {
        SessionCookie::for_url(&self.config.public_url)
    }
}
