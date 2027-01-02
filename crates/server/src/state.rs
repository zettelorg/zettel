//! What every handler can reach.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_db::previews::StoredPreviews;
use zettel_db::{Db, NewWorkspaceRules};
use zettel_fetch::Fetcher;

use crate::activity::ReadCounts;
use crate::app_error::AppError;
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
use crate::meaning::Meaning;
use crate::public::{Addresses, Unread};
use crate::search::Search;
use crate::sso::SsoProviderState;

/// Everything a handler can reach. Cheap to clone, and clones share everything: each layer of the router has one of
/// its own, and takes another one for every request.
#[derive(Debug, Clone)]
pub struct AppState {
    parts: Arc<Parts>,
}

#[derive(Debug, Clone)]
struct Parts {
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
    meaning: Option<Meaning>,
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
    /// A server on which nobody can open the content of a page, until [`AppState::with_collab`] says where
    /// it is saved.
    ///
    /// Also makes ring the TLS provider of this process. Without one, making any
    /// `reqwest::Client` panics, in the tests as well.
    #[must_use]
    pub fn new(db: Db, config: Config) -> Self {
        zettel_tls::use_ring();
        let secret_key = config.secret_key.as_ref();
        let sso = config.sso.clone();
        let sso = sso.map(|sso| SsoProviderState::new(sso, secret_key));
        let cpu = Cpu::default();
        let fetcher = config.link_previews.fetcher();
        let db = db.with_new_workspaces(new_workspaces(&config));
        // Where previews are turned off nobody is shown a stored one.
        let db = db.with_stored_previews(match fetcher {
            Some(_) => StoredPreviews::Shown,
            None => StoredPreviews::Hidden,
        });
        let parts = Parts {
            collab: Collab::closed(cpu.clone()),
            search: Search::in_memory(db.clone(), cpu.clone()),
            meaning: None,
            cpu,
            assistant: Arc::new(Assistant::new(config.secret_key.as_ref())),
            addresses: Arc::new(Addresses::new(config.secret_key.as_ref())),
            files: Files::default(),
            exports: Exports::with(config.memory),
            content_turns: ContentTurns::default(),
            unread: Unread::with(config.memory),
            db: db
                .with_ai(config.ai.into())
                .with_public_links(config.public_links.into())
                .with_origin(config.public_url.origin()),
            sso: sso.map(Arc::new),
            config: Arc::new(config),
            hasher: PasswordHasher::default(),
            limits: Arc::default(),
            event_sockets: EventSockets::default(),
            read_counts: Arc::default(),
            fetcher,
            shutdown: CancellationToken::new(),
            sockets: TaskTracker::new(),
        };
        Self {
            parts: Arc::new(parts),
        }
    }

    /// The same with something else in it, for this one and whoever gets a clone of it from now on.
    fn but(self, change: impl FnOnce(&mut Parts)) -> Self {
        let mut parts = Arc::unwrap_or_clone(self.parts);
        change(&mut parts);
        Self {
            parts: Arc::new(parts),
        }
    }

    /// The same with another hasher.
    #[must_use]
    pub fn with_hasher(self, hasher: PasswordHasher) -> Self {
        self.but(|parts| parts.hasher = hasher)
    }

    /// The same with these open pages, and the processor that they use. Their sockets hear from now on what is
    /// committed.
    #[must_use]
    pub fn with_collab(self, collab: Collab) -> Self {
        collab.follow(self.db());
        self.but(|parts| {
            parts.cpu = collab.cpu().clone();
            parts.collab = collab;
        })
    }

    /// The same with these search indexes.
    #[must_use]
    pub fn with_search(self, search: Search) -> Self {
        self.but(|parts| parts.search = search)
    }

    /// The same that also finds pages by what they mean.
    #[must_use]
    pub fn with_meaning(self, meaning: Meaning) -> Self {
        self.but(|parts| parts.meaning = Some(meaning))
    }

    /// The same that fetches what links lead to in another way, such as from an internet of a test.
    #[must_use]
    pub fn with_fetcher(self, fetcher: Fetcher) -> Self {
        self.but(|parts| parts.fetcher = Some(fetcher))
    }

    /// The same that answers so many questions and writes so many texts at a time. The others wait.
    #[must_use]
    pub fn with_answers_at_once(self, places: usize) -> Self {
        self.but(|parts| {
            let assistant = Assistant::new(parts.config.secret_key.as_ref());
            parts.assistant = Arc::new(assistant.with_places(places));
        })
    }

    /// The same with event sockets that a test can hold back and announce things to.
    #[cfg(test)]
    pub(crate) fn with_event_sockets(self, event_sockets: EventSockets) -> Self {
        self.but(|parts| parts.event_sockets = event_sockets)
    }

    /// The database handle.
    #[must_use]
    pub fn db(&self) -> &Db {
        &self.parts.db
    }

    #[must_use]
    pub fn config(&self) -> &Config {
        &self.parts.config
    }

    #[must_use]
    pub fn hasher(&self) -> &PasswordHasher {
        &self.parts.hasher
    }

    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.parts.limits
    }

    pub(crate) fn event_sockets(&self) -> &EventSockets {
        &self.parts.event_sockets
    }

    /// For work that takes longer than a moment.
    #[must_use]
    pub fn cpu(&self) -> &Cpu {
        &self.parts.cpu
    }

    /// The pages that people have open.
    #[must_use]
    pub fn collab(&self) -> &Collab {
        &self.parts.collab
    }

    /// Whether something that somebody asked of the assistant goes on after its answer: a question, help with a text or
    /// the check of a connection. It does from that answer on until all that comes of it is stored.
    #[must_use]
    pub fn is_assistant_at_work(&self) -> bool {
        self.parts.assistant.is_at_work()
    }

    pub(crate) fn assistant(&self) -> &Assistant {
        &self.parts.assistant
    }

    /// Where the addresses of public links are made and opened.
    pub(crate) fn addresses(&self) -> &Addresses {
        &self.parts.addresses
    }

    /// What uploads and downloads share.
    #[must_use]
    pub fn files(&self) -> &Files {
        &self.parts.files
    }

    /// What exports share.
    #[must_use]
    pub fn exports(&self) -> &Exports {
        &self.parts.exports
    }

    /// The search indexes.
    #[must_use]
    pub fn search(&self) -> &Search {
        &self.parts.search
    }

    /// What knows what pages mean. `None` where that is turned off.
    #[must_use]
    pub fn meaning(&self) -> Option<&Meaning> {
        self.parts.meaning.as_ref()
    }

    /// What fetches the previews of links. `None` where they are turned off.
    #[must_use]
    pub fn fetcher(&self) -> Option<&Fetcher> {
        self.parts.fetcher.as_ref()
    }

    /// Whose turn it is to read, change or copy large pages for the API.
    pub(crate) fn content_turns(&self) -> &ContentTurns {
        &self.parts.content_turns
    }

    /// The answers that visitors have not taken yet.
    pub(crate) fn unread(&self) -> &Unread {
        &self.parts.unread
    }

    /// What programs have read, until it is stored.
    pub(crate) fn read_counts(&self) -> &ReadCounts {
        &self.parts.read_counts
    }

    /// The provider people can sign in through, if there is one.
    #[must_use]
    pub fn sso(&self) -> Option<&Arc<SsoProviderState>> {
        self.parts.sso.as_ref()
    }

    /// Cancelled when the server begins to stop. A request that would otherwise never end must
    /// watch it.
    #[must_use]
    pub fn shutdown(&self) -> &CancellationToken {
        &self.parts.shutdown
    }

    /// Does all of `work`, also if whoever asked for it goes away meanwhile: for a change that something has to follow once it
    /// is stored. What waits for the last sockets when the server stops waits for this as well.
    ///
    /// # Errors
    ///
    /// Fails if `work` panics.
    pub(crate) async fn to_its_end<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, AppError> {
        let done = self.sockets().spawn(work).await;
        done.map_err(|error| AppError::Internal(error.into()))
    }

    /// Tasks that serve upgraded connections, which axum does not wait for.
    #[must_use]
    pub fn sockets(&self) -> &TaskTracker {
        &self.parts.sockets
    }

    /// How this server writes and reads its session cookie.
    #[must_use]
    pub fn session_cookie(&self) -> SessionCookie {
        SessionCookie::for_url(&self.parts.config.public_url)
    }
}
