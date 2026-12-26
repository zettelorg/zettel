//! What every event socket of a server shares.

use std::sync::Arc;

use tokio::sync::broadcast;
use zettel_db::{Committed, Db};

use super::limits::SocketLimits;
use super::socket::Pace;

/// How this server's event sockets work. Clones share the limits.
#[derive(Debug, Clone, Default)]
pub(crate) struct EventSockets {
    pub(super) limits: SocketLimits,
    pub(super) pace: Pace,
    #[cfg(test)]
    pub(super) hooks: Option<super::socket::tests::Hooks>,
}

impl EventSockets {
    /// Every commit from now on. A test may announce others instead.
    pub(super) fn subscribe(&self, db: &Db) -> broadcast::Receiver<Arc<Committed>> {
        #[cfg(test)]
        if let Some(hooks) = &self.hooks {
            return hooks.commits.subscribe();
        }
        db.signals()
    }

    #[cfg(test)]
    pub(super) async fn hold_back(&self) {
        if let Some(hooks) = &self.hooks {
            hooks.hold_back().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use zettel_test_support::unreachable_pool;

    use super::*;
    use crate::{AppState, Config};

    /// The tests of the sockets have a pace of their own, so nothing else would notice another one here.
    #[tokio::test]
    async fn a_server_looks_after_its_sockets_as_often_as_promised() {
        let db = Db::from_pool(unreachable_pool().unwrap());
        let state = AppState::new(db, Config::for_tests());
        let Pace {
            ping,
            silence,
            check,
        } = state.event_sockets().pace;
        let promised = [20, 60, 300].map(Duration::from_secs);
        assert_eq!([ping, silence, check], promised);
    }
}
