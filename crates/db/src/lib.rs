//! Everything that talks to Postgres. This is the only application crate that
//! uses `sqlx`: the rest of the workspace holds a [`Db`] and handles a
//! [`DbError`], and never sees a pool, a connection or a `sqlx` error.
//!
//! Queries use sqlx's runtime API (`query_as`), not the compile-time-checked
//! `query!` macros, so building never needs a live database or an offline
//! query cache. The tests in `tests/` are what check the SQL.

pub mod access;
pub mod assistant;
mod audit;
mod authority;
pub mod body;
mod cleanup;
mod clock;
mod codec;
pub mod comments;
mod connect;
pub mod databases;
mod editor;
mod error;
pub mod files;
mod identity;
pub mod imports;
pub mod inbox;
mod inspect;
mod last_used;
pub mod meaning;
mod once;
mod one_moment;
mod one_of_several;
mod password;
mod personal;
pub mod previews;
mod principal;
pub mod properties;
pub mod public;
mod queue;
mod reach;
mod refusals;
mod removal;
pub mod rows;
mod scope;
pub mod search;
mod secret;
mod secret_keys;
mod signal;
pub mod sql;
pub mod sso;
mod steps;
mod stub;
pub mod tags;
mod tenancy;
pub mod tree;
mod write;

pub use access::{PageList, ReadableLists, Standing, Visit};
pub use audit::{Actor, InstanceAudit, WorkspaceAudit};
pub use authority::Authority;
pub use clock::Clock;
pub use connect::{PLANNER, connect_to_change, connect_to_inspect};
pub use error::{Constraint, DbError, Refusal};
pub use identity::{NewAccount, NewSession, ResetIssuer, SESSION_LIFETIME, SetupState};
pub use inspect::{Table, Totals, Walk, is_unreadable};
pub use once::{DoneAlready, NameOfChange, NamedChange, StepName, StepNumber};
pub use one_of_several::{Candidate, Mixed, Named, PersonSaid};
pub use password::{NotAHash, PasswordHash, VerifiedPassword};
pub use principal::{
    Arrival, Channel, ClientInfo, Credential, InstanceAdmin, Principal, Reach, SessionPrincipal,
};
pub use removal::Removed;
pub use scope::{CameWith, Scope};
pub use secret::{Secret, SecretHash, SessionSecret};
pub use secret_keys::{Emptied, KeyId, KeyUse, Others};
pub use signal::{AccountSignal, Committed, KnownTo, PageSet, Readers, WorkspaceSignal};
pub use steps::in_time;
pub use stub::NotBuilt;
pub use tenancy::{ActivityLine, Invitee, NewReads, NewWorkspaceRules, WorkspaceMakers};
pub use tree::{PageAccess, PageFacts, PageIds, PagePlace, TreeFrom, WantedTree, Way};
pub use write::WRITE_LIMIT;

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::{Notify, Semaphore, broadcast};
use tokio_util::task::TaskTracker;
use zettel_api::{Offered, PublicLinksSwitch};

use crate::body::Told;
use crate::last_used::LastUsed;
use crate::previews::StoredPreviews;
use crate::public::{LinkEnds, Opened};
use crate::queue::Queue;
use crate::removal::Removals;
use crate::signal::Hub;
use crate::write::Places;

/// How long [`Db::close`] waits for commits that are still running. More than one may take.
const CLOSE_LIMIT: Duration = Duration::from_secs(15);

/// How long it then waits for connections that are in use. One whose other end went silent while it was given
/// back to the pool never comes back: sqlx asks it for a sign of life without a limit.
const DISCONNECT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

/// A handle to the database. Cheap to clone, and every clone announces to the same subscribers.
#[derive(Debug, Clone)]
pub struct Db {
    pool: PgPool,
    /// For writing what people type, and what is made from it in the background: requests that take every
    /// connection of the other pool must not keep it waiting, nor the other way round.
    body_pool: PgPool,
    /// For the chunks of files, which must not take every connection either.
    chunk_turns: Arc<Semaphore>,
    /// Something is gone, and much of it is still stored: see `removal.rs` and `files/dropped.rs`.
    dropped: Arc<Notify>,
    /// There is an import to analyse, or to run: see `imports/job.rs`.
    imports_due: Arc<Notify>,
    /// Somebody has asked for the preview of a link: see `previews/work.rs`.
    previews_due: Arc<Notify>,
    /// Search has to read pages again: see `search/again.rs`.
    read_again_due: Arc<Notify>,
    removals: Removals,
    hub: Hub,
    queue: Queue,
    /// How many changes are on their way, and of which nobody knows the end: see `write/places.rs`.
    places: Places,
    last_used: LastUsed,
    /// How often public links were opened, until it is stored.
    opened: Opened,
    /// Public links that end by themselves, or need a second look.
    link_ends: LinkEnds,
    /// Whether they open anything on this server, whatever the workspaces say.
    public_links: PublicLinksSwitch,
    /// Where browsers find this server, such as `https://notes.example.org`.
    origin: Arc<str>,
    /// Whether anybody is shown what was found behind a link.
    stored_previews: StoredPreviews,
    told: Told,
    new_workspaces: NewWorkspaceRules,
    /// Whether this server has anything to do with AI, for whoever asks who they are.
    ai: Offered,
    /// What time it is for the ids of comments.
    clock: Clock,
    /// The comment threads about words that this server is making.
    placings: comments::Placings,
    /// Running commits, and what is written after an answer. They finish even if the request that
    /// started them does not.
    commits: TaskTracker,
}

impl Db {
    /// Wraps an already-connected (or lazily connecting) pool. It applies no
    /// migrations; the test harness, whose databases are migrated clones, is
    /// the intended caller. The server uses [`body::start`].
    #[must_use]
    pub fn from_pool(pool: PgPool) -> Self {
        Self::from_pools(pool.clone(), pool)
    }

    pub(crate) fn from_pools(pool: PgPool, body_pool: PgPool) -> Self {
        Self {
            pool,
            body_pool,
            chunk_turns: Arc::new(Semaphore::new(files::CHUNKS_AT_ONCE)),
            dropped: Arc::default(),
            imports_due: Arc::default(),
            previews_due: Arc::default(),
            read_again_due: Arc::default(),
            removals: Removals::default(),
            hub: Hub::new(),
            queue: Queue::default(),
            places: Places::default(),
            last_used: LastUsed::default(),
            opened: Opened::default(),
            link_ends: LinkEnds::default(),
            public_links: PublicLinksSwitch::On,
            // The addresses of pages are paths for a handle that nobody has told of its server.
            origin: Arc::default(),
            stored_previews: StoredPreviews::Shown,
            told: Told::default(),
            new_workspaces: NewWorkspaceRules::default(),
            ai: Offered::On,
            clock: Clock::default(),
            placings: comments::Placings::default(),
            commits: TaskTracker::new(),
        }
    }

    /// The same handle for a server on which public links are turned on or off. Off, they are kept and open nothing.
    #[must_use]
    pub fn with_public_links(self, public_links: PublicLinksSwitch) -> Self {
        Self {
            public_links,
            ..self
        }
    }

    /// The same handle for a server that browsers find at `origin`: a scheme, a host and a port. The addresses of pages
    /// begin with it.
    #[must_use]
    pub fn with_origin(self, origin: &str) -> Self {
        Self {
            origin: origin.into(),
            ..self
        }
    }

    /// The same handle for a server on which AI is turned on or off. It is told to everybody who signs in. Whoever
    /// would send something asks the setting itself.
    #[must_use]
    pub fn with_ai(self, ai: Offered) -> Self {
        Self { ai, ..self }
    }

    /// The same handle for a server whose clock says something else.
    #[must_use]
    pub fn with_clock(self, clock: Clock) -> Self {
        Self { clock, ..self }
    }

    /// The same handle for a server that shows the previews of links that are stored, or shows them to nobody.
    /// Hidden, they are kept.
    #[must_use]
    pub fn with_stored_previews(self, stored_previews: StoredPreviews) -> Self {
        Self {
            stored_previews,
            ..self
        }
    }

    /// Asks the database to answer a trivial query. It can take as long as
    /// acquiring a connection does, so callers that need a bound add one.
    ///
    /// # Errors
    ///
    /// Fails if no connection can be acquired or the query fails.
    pub async fn ping(&self) -> Result<(), DbError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Whether every connection for requests is in use, so that nobody else gets one before somebody is done.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.pool.num_idle() == 0 && self.pool.size() >= self.pool.options().get_max_connections()
    }

    /// Everything committed from now on, in the order it was committed within each workspace. A
    /// subscriber that falls 1024 commits behind is told that it missed some.
    #[must_use]
    pub fn signals(&self) -> broadcast::Receiver<Arc<Committed>> {
        self.hub.subscribe()
    }

    /// Has `listen` called with every commit from now on, **before whoever made the change is told that it is
    /// done**. So nobody can hear that a right is taken away while this server still acts as if it were not.
    /// It must return at once and wait for nothing: whoever commits waits for it. Everybody else takes
    /// [`Db::signals`].
    pub fn listen(&self, listen: impl Fn(&Committed) + Send + Sync + 'static) {
        self.hub.listen(listen);
    }

    /// Waits for running commits, up to a limit, then closes every connection. Call it last. It always ends.
    pub async fn close(&self) {
        self.commits.close();
        if tokio::time::timeout(CLOSE_LIMIT, self.commits.wait())
            .await
            .is_err()
        {
            tracing::warn!("closing the database while something is still being written");
        }
        let closed = async { tokio::join!(self.body_pool.close(), self.pool.close()) };
        if tokio::time::timeout(DISCONNECT_LIMIT, closed)
            .await
            .is_err()
        {
            tracing::warn!("a connection to the database is still in use, and is given up");
        }
    }
}
