//! What every handler can reach.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_db::previews::StoredPreviews;
use zettel_db::{Db, NewWorkspaceRules};
use zettel_fetch::Fetcher;

use crate::activity::ReadCounts;
use crate::assistant::Assistant;
use crate::auth::{PasswordHasher, SessionCookie};
use crate::collab::Collab;
use crate::config::Config;
use crate::content::ContentTurns;
use crate::cpu::Cpu;
use crate::events::EventSockets;
use crate::exports::Exports;
use crate::files::Files;
use crate::http::Limits;
use crate::public::{Addresses, Unread};
use crate::search::Search;
use crate::sso::SsoProviderState;

/// Everything a handler can reach. Cheap to clone, and clones share everything.
#[derive(Debug, Clone)]
pub struct AppState {
    db: Db,
    config: Arc<Config>,
    hasher: PasswordHasher,
    limits: Arc<Limits>,
    event_sockets: EventSockets,
    cpu: Cpu,
    assistant: Arc<Assistant>,
    addresses: Arc<Addresses>,
    collab: Collab,
    files: Files,
    exports: Exports,
    content_turns: ContentTurns,
    unread: Unread,
    read_counts: Arc<ReadCounts>,
    search: Search,
    fetcher: Option<Fetcher>,
    sso: Option<Arc<SsoProviderState>>,
    shutdown: CancellationToken,
    sockets: TaskTracker,
}

/// The addresses that rules for groups of the provider name are reserved, whether there is such a workspace or not.
fn new_workspaces(config: &Config) -> NewWorkspaceRules {
    let joins = config.sso.iter().flat_map(|sso| &sso.workspaces);
    let fills = config.sso.iter().flat_map(|sso| &sso.groups);
    let named = joins.map(|rule| &rule.workspace);
    let named = named.chain(fills.map(|rule| &rule.workspace));
    NewWorkspaceRules {
        makers: config.new_workspaces,
        reserved: named.cloned().collect(),
    }
}

impl AppState {
    /// The state of a server on the database that `config` names, whose migrations are applied first. For
    /// whoever has no [`Db`] of their own.
    ///
    /// # Errors
    ///
    /// Fails if the database cannot be reached or migrated.
    pub async fn connect(config: Config) -> anyhow::Result<Self> {
        let db = zettel_db::connect_and_migrate(config.database_url.expose()).await?;
        Ok(Self::new(db, config))
    }

    /// A server on which nobody can open the content of a page, until [`AppState::with_collab`] says where
    /// it is saved.
    ///
    /// Also makes ring the TLS provider of this process. Without one, making any
    /// `reqwest::Client` panics, in the tests as well.
    #[must_use]
    pub fn new(db: Db, config: Config) -> Self {
        zettel_tls::use_ring();
        let sso = config.sso.clone().map(SsoProviderState::new);
        let cpu = Cpu::default();
        let fetcher = config.link_previews.fetcher();
        let db = db.with_new_workspaces(new_workspaces(&config));
        let addresses = Addresses::new(config.secret_key.as_ref());
        let db = db.with_link_addresses(addresses.keeping());
        // Where previews are turned off nobody is shown a stored one.
        let db = db.with_stored_previews(match fetcher {
            Some(_) => StoredPreviews::Shown,
            None => StoredPreviews::Hidden,
        });
        Self {
            collab: Collab::closed(cpu.clone()),
            search: Search::in_memory(db.clone(), cpu.clone()),
            cpu,
            assistant: Arc::new(Assistant::new(config.secret_key.as_ref())),
            addresses: Arc::new(addresses),
            files: Files::default(),
            exports: Exports::with(config.memory),
            content_turns: ContentTurns::default(),
            unread: Unread::with(config.memory),
            db: db.with_public_links(config.public_links.into()),
            sso: sso.map(Arc::new),
            config: Arc::new(config),
            hasher: PasswordHasher::default(),
            limits: Arc::default(),
            event_sockets: EventSockets::default(),
            read_counts: Arc::default(),
            fetcher,
            shutdown: CancellationToken::new(),
            sockets: TaskTracker::new(),
        }
    }

    /// The same with another hasher.
    #[must_use]
    pub fn with_hasher(self, hasher: PasswordHasher) -> Self {
        Self { hasher, ..self }
    }

    /// The same with these open pages, and the processor that they use. Their sockets hear from now on what is
    /// committed.
    #[must_use]
    pub fn with_collab(self, collab: Collab) -> Self {
        collab.follow(&self.db);
        Self {
            cpu: collab.cpu().clone(),
            collab,
            ..self
        }
    }

    /// The same with these search indexes.
    #[must_use]
    pub fn with_search(self, search: Search) -> Self {
        Self { search, ..self }
    }

    /// The same that fetches what links lead to in another way, such as from an internet of a test.
    #[must_use]
    pub fn with_fetcher(self, fetcher: Fetcher) -> Self {
        let fetcher = Some(fetcher);
        Self { fetcher, ..self }
    }

    /// The same with event sockets that a test can hold back and announce things to.
    #[cfg(test)]
    pub(crate) fn with_event_sockets(self, event_sockets: EventSockets) -> Self {
        Self {
            event_sockets,
            ..self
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

    #[must_use]
    pub fn hasher(&self) -> &PasswordHasher {
        &self.hasher
    }

    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    pub(crate) fn event_sockets(&self) -> &EventSockets {
        &self.event_sockets
    }

    /// For work that takes longer than a moment.
    #[must_use]
    pub fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    /// The pages that people have open.
    #[must_use]
    pub fn collab(&self) -> &Collab {
        &self.collab
    }

    pub(crate) fn assistant(&self) -> &Assistant {
        &self.assistant
    }

    /// Where the addresses of public links are made and opened.
    pub(crate) fn addresses(&self) -> &Addresses {
        &self.addresses
    }

    /// What uploads and downloads share.
    #[must_use]
    pub fn files(&self) -> &Files {
        &self.files
    }

    /// What exports share.
    #[must_use]
    pub fn exports(&self) -> &Exports {
        &self.exports
    }

    /// The search indexes.
    #[must_use]
    pub fn search(&self) -> &Search {
        &self.search
    }

    /// What fetches the previews of links. `None` where they are turned off.
    #[must_use]
    pub fn fetcher(&self) -> Option<&Fetcher> {
        self.fetcher.as_ref()
    }

    /// Whose turn it is to read, change or copy large pages for the API.
    pub(crate) fn content_turns(&self) -> &ContentTurns {
        &self.content_turns
    }

    /// The answers that visitors have not taken yet.
    pub(crate) fn unread(&self) -> &Unread {
        &self.unread
    }

    /// What programs have read, until it is stored.
    pub(crate) fn read_counts(&self) -> &ReadCounts {
        &self.read_counts
    }

    /// The provider people can sign in through, if there is one.
    #[must_use]
    pub fn sso(&self) -> Option<&Arc<SsoProviderState>> {
        self.sso.as_ref()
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
