//! What every handler can reach.

use std::sync::Arc;

use zettel_db::Db;

use crate::config::Config;

/// Everything a handler can reach. Cheap to clone.
#[derive(Debug, Clone)]
pub struct AppState {
    db: Db,
    config: Arc<Config>,
}

impl AppState {
    #[must_use]
    pub fn new(db: Db, config: Config) -> Self {
        Self {
            db,
            config: Arc::new(config),
        }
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
}
