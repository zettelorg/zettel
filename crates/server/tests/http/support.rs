//! Calls to the real router without a socket (`tower::ServiceExt::oneshot`).
//!
//! Helpers return `anyhow::Result`: clippy's test allowances cover `#[test]` bodies, not what they
//! call.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use anyhow::{Context as _, Result};
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderName, Method, Request, StatusCode, header};
use axum::response::Response;
use axum::{Extension, Router};
use serde::de::DeserializeOwned;
use tokio::runtime::Handle;
use tokio::sync::broadcast::Receiver;
use tokio::task::spawn_blocking;
use tower::ServiceExt;
use tower_http::decompression::Decompression;
use zettel_api::{ApiErrorBody, ApiErrorCode, ChangeKey};
use zettel_db::body::{ServerLock, Started};
use zettel_db::{Channel, Committed, Db, NotBuilt};
use zettel_fetch::{Allowed, Fetcher, Rules, Schemes};
use zettel_fetch_mock::Internet;
use zettel_server::auth::{HashingRoom, PasswordHasher};
use zettel_server::collab::WriterDb;
use zettel_server::{AppState, Collab, Config, Cpu, Haste, Meaning, Memory, Search, SecretKey};
use zettel_test_support::fixtures::Actor;
use zettel_test_support::{TestDb, unreachable_pool};

use crate::described;

/// Which site the page belongs to that a request comes from. Browsers add it to every request.
pub(crate) const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

pub(crate) const CHANGE_KEY: HeaderName = HeaderName::from_static("change-key");

/// How an answer is asked to be packed on its way. A browser asks for that with every request, so the tests do it
/// too: the requests of an application take these in turn, and [`Call::send`] unpacks what comes. Whatever a
/// route answers with is so read to its end by a compression as well, without a test of its own for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Packing {
    Plain,
    Gzip,
    Brotli,
}

impl Packing {
    const IN_TURN: [Self; 3] = [Self::Plain, Self::Gzip, Self::Brotli];

    /// What `Content-Encoding` calls it.
    pub(crate) const fn name(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::Gzip => Some("gzip"),
            Self::Brotli => Some("br"),
        }
    }
}

/// Every row of every table, whole, each with the name of its table: to see that nothing at all is different
/// after a request.
pub(crate) async fn whole_rows(db: &TestDb) -> Result<std::collections::BTreeSet<String>> {
    let rows = db
        .texts(
            "SELECT c.relname || ' ' || row::text
               FROM pg_class c, unnest(xpath('//r/text()', query_to_xml(format(
                      'SELECT to_jsonb(t) AS r FROM %I t', c.relname), true, false, ''))) AS row
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'",
            &[],
        )
        .await?;
    anyhow::ensure!(rows.len() > 50, "too few rows: {rows:?}");
    Ok(rows.into_iter().flatten().collect())
}

/// The application, served to one test.
#[derive(Debug, Clone)]
pub(crate) struct App {
    router: Router,
    /// The handle that it works with.
    db: Db,
    /// What the server has.
    state: AppState,
    /// What keeps the right to write the text of pages, for as long as the application is there.
    rooms: Option<Arc<Rooms>>,
    /// How many requests were made for it: the next one is packed as its turn says.
    asked: Arc<AtomicUsize>,
}

#[derive(Debug)]
struct Rooms {
    state: AppState,
    _lock: ServerLock,
}

/// The setup of the servers of these tests: that of [`Config::for_tests`] with a secret key, as the documentation
/// asks every server to have one. So they keep the addresses of public links. A test of a server without one
/// says so with [`App::with_config`].
pub(crate) fn config() -> Config {
    let key = SecretKey::parse("ZETTEL_SECRET_KEY", &"5e".repeat(32));
    Config {
        secret_key: key.ok().map(Into::into),
        ..Config::for_tests()
    }
}

#[test]
fn the_servers_of_these_tests_have_a_secret_key() {
    assert!(config().secret_key.is_some());
}

/// Fetches from this internet by the usual rules, and also without encryption, so that no test needs a certificate.
pub(crate) fn fetcher_in(internet: &Internet) -> Fetcher {
    let rules = Rules::new(Schemes::HttpToo, Allowed::default(), Vec::new());
    Fetcher::with_network(rules, Arc::new(internet.clone()))
}

impl App {
    pub(crate) fn new(db: &TestDb) -> Self {
        Self::with_config(db, config())
    }

    /// One of several that have their search indexes, their connections and what they know of the meaning of pages in common.
    pub(crate) fn with_search(db: &Db, search: &Search, meaning: &Meaning) -> Self {
        let state = AppState::new(db.clone(), config());
        let state = state.with_search(search.clone());
        Self::with_state(state.with_meaning(meaning.clone()))
    }

    pub(crate) fn with_config(db: &TestDb, config: Config) -> Self {
        let db = Db::from_pool(db.pool().clone());
        Self::with_state(AppState::new(db, config))
    }

    pub(crate) fn with_state(state: AppState) -> Self {
        Self {
            db: state.db().clone(),
            router: zettel_server::router(state.clone()),
            state,
            rooms: None,
            asked: Arc::default(),
        }
    }

    /// One on which pages can be opened and their text changed, as on the real server. It takes that right
    /// from whoever has had it on this database, so there is one of them at a time.
    pub(crate) async fn with_rooms(db: &TestDb) -> Result<Self> {
        // On a thread of its own: the compiler cannot tell that this may go from one thread to another, as a
        // test that goes through several worlds at once would need.
        let (url, runtime) = (db.url(), Handle::current());
        let started = spawn_blocking(move || runtime.block_on(zettel_db::body::start(&url)));
        let Started { db, lock, writer } = started.await??;
        let cpu = Cpu::default();
        let collab = Collab::new(
            WriterDb::new(db.clone(), writer),
            cpu.clone(),
            Memory::from_mib(1024),
        );
        let search = Search::in_memory(db.clone(), cpu);
        let state = AppState::new(db, config());
        let state = state.with_collab(collab).with_search(search);
        let app = Self::with_state(state.clone());
        let rooms = Rooms { state, _lock: lock };
        Ok(Self {
            rooms: Some(Arc::new(rooms)),
            ..app
        })
    }

    /// The same server, with rooms, that fetches from this internet and not from the one of this machine.
    pub(crate) fn fetching_from(self, internet: &Internet) -> Result<Self> {
        let rooms = self.rooms.and_then(Arc::into_inner);
        let Rooms { state, _lock } = rooms.context("it has no rooms, or somebody else has them")?;
        let state = state.with_fetcher(fetcher_in(internet));
        let app = Self::with_state(state.clone());
        Ok(Self {
            rooms: Some(Arc::new(Rooms { state, _lock })),
            ..app
        })
    }

    /// The same server, with rooms, that knows what pages mean.
    pub(crate) fn knowing(self, meaning: &Meaning) -> Result<Self> {
        let rooms = self.rooms.and_then(Arc::into_inner);
        let Rooms { state, _lock } = rooms.context("it has no rooms, or somebody else has them")?;
        let state = state.with_meaning(meaning.clone());
        let app = Self::with_state(state.clone());
        Ok(Self {
            rooms: Some(Arc::new(Rooms { state, _lock })),
            ..app
        })
    }

    /// What the server asks, which hears what it does itself.
    pub(crate) fn database(&self) -> &Db {
        &self.db
    }

    /// Whether the assistant does something still that somebody has asked for, and whose answer they have.
    pub(crate) fn is_assistant_at_work(&self) -> bool {
        self.state.is_assistant_at_work()
    }

    /// What the server has, for one with rooms.
    pub(crate) fn state(&self) -> Result<&AppState> {
        let rooms = self.rooms.as_ref().context("it has no rooms")?;
        Ok(&rooms.state)
    }

    /// Saves everything and gives the connections back. Only one with rooms does something by itself.
    pub(crate) async fn stop(self) {
        if let Some(rooms) = &self.rooms {
            rooms.state.collab().stop().await;
            rooms.state.search().stop().await;
            rooms.state.db().close().await;
        }
    }

    /// One that has no room to hash a password, so every request that needs it is `rate_limited`. For
    /// a test that a refusal comes before the hash. Also send one request that does need it.
    pub(crate) fn that_cannot_hash(db: &TestDb) -> Self {
        let no_room = HashingRoom {
            running: 0,
            waiting: 0,
        };
        let db = Db::from_pool(db.pool().clone());
        let state = AppState::new(db, config());
        Self::with_state(state.with_hasher(PasswordHasher::new(no_room)))
    }

    /// One in which every request comes from an AI client, as the server passes one on.
    pub(crate) fn for_ai_clients(db: &TestDb) -> Self {
        let db = Db::from_pool(db.pool().clone());
        let app = Self::with_state(AppState::new(db, config()));
        Self {
            router: app.router.layer(Extension(Channel::Mcp)),
            ..app
        }
    }

    /// One with connections of its own, so that [`App::settled`] can wait for it and the test still has
    /// its own.
    pub(crate) async fn apart(db: &TestDb) -> Result<Self> {
        let db = zettel_db::connect_to_change(&db.url()).await?;
        Ok(Self::with_state(AppState::new(db, config())))
    }

    /// Waits for what this one writes after its answers, such as when a session was last used, and gives
    /// its connections back: it answers nothing afterwards. For one of [`App::apart`], or with rooms.
    pub(crate) async fn settled(self) {
        if self.rooms.is_some() {
            return self.stop().await;
        }
        self.db.close().await;
    }

    /// The same server, asked by its own assistant: only a request that the server makes itself comes this way,
    /// with the session of the person it asks for.
    pub(crate) fn as_the_assistant(&self) -> Self {
        Self {
            router: self.router.clone().layer(Extension(Channel::Assistant)),
            ..self.clone()
        }
    }

    /// One behind a proxy, which says in `X-Forwarded-For` where a request comes from.
    pub(crate) fn behind_a_proxy(db: &TestDb) -> Self {
        let proxy = IpAddr::from([10, 0, 0, 1]);
        let config = Config {
            trusted_proxies: vec![proxy.into()],
            ..config()
        };
        let app = Self::with_config(db, config);
        let peer = ConnectInfo(SocketAddr::new(proxy, 443));
        Self {
            router: app.router.layer(Extension(peer)),
            ..app
        }
    }

    /// One whose database never answers.
    pub(crate) fn without_database() -> Result<Self> {
        Self::without_database_but(config())
    }

    /// The same, with settings of its own.
    pub(crate) fn without_database_but(config: Config) -> Result<Self> {
        let db = Db::from_pool(unreachable_pool()?);
        Ok(Self::with_state(AppState::new(db, config)))
    }

    /// What this server announces from now on.
    pub(crate) fn commits(&self) -> Receiver<Arc<Committed>> {
        self.db.signals()
    }

    pub(crate) async fn get(&self, uri: &str) -> Result<Answer> {
        self.call(Method::GET, uri).send().await
    }

    /// A request to add credentials and a body to. It comes from the UI of this server, so the
    /// cross-site rule lets it pass: see [`App::call_from_anywhere`].
    pub(crate) fn call(&self, method: Method, uri: &str) -> Call {
        let call = self.call_from_anywhere(method, uri);
        call.header(SEC_FETCH_SITE, "same-origin")
    }

    /// A request that says nothing about where it comes from.
    pub(crate) fn call_from_anywhere(&self, method: Method, uri: &str) -> Call {
        let turn = self.asked.fetch_add(1, Ordering::Relaxed) % Packing::IN_TURN.len();
        Call {
            router: self.router.clone(),
            method,
            uri: uri.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
            packing: Packing::IN_TURN
                .get(turn)
                .copied()
                .unwrap_or(Packing::Plain),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Call {
    router: Router,
    method: Method,
    uri: String,
    headers: Vec<(HeaderName, String)>,
    body: Vec<u8>,
    /// How [`Call::send`] asks for the answer.
    packing: Packing,
}

impl Call {
    /// Asks for the answer packed like this, and not as the turn of the request would have it.
    pub(crate) fn packed(mut self, packing: Packing) -> Self {
        self.packing = packing;
        self
    }

    /// Adds a header. `Sec-Fetch-Site` takes the place of the one that [`App::call`] gave.
    pub(crate) fn header(mut self, name: HeaderName, value: impl Into<String>) -> Self {
        if name == SEC_FETCH_SITE {
            self.headers.retain(|(other, _)| *other != name);
        }
        self.headers.push((name, value.into()));
        self
    }

    /// Signs the request in as `actor`, with the cookie for plain HTTP.
    pub(crate) fn cookie(self, actor: &Actor) -> Self {
        self.header(header::COOKIE, actor.cookie())
    }

    /// Names the change that is asked for.
    pub(crate) fn key(self, key: ChangeKey) -> Self {
        self.header(CHANGE_KEY, key.0.to_string())
    }

    /// Sends `body` as JSON, whether it is or not.
    pub(crate) fn json(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self.header(header::CONTENT_TYPE, "application/json")
    }

    /// Sends `body` as the bytes of a file, with its length as a browser gives it.
    pub(crate) fn bytes(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        let length = self.body.len().to_string();
        self.header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_LENGTH, length)
    }

    /// Sends `body` as an HTML form does.
    pub(crate) fn form(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
    }

    /// Sends the request and reads the answer, without holding it against the document: that describes what a
    /// client gets, and no client asks as the assistant of the server does.
    pub(crate) async fn undescribed(self) -> Result<Answer> {
        let mut request = Request::builder().method(self.method).uri(self.uri);
        for (name, value) in self.headers {
            request = request.header(name, value);
        }
        let request = request.body(Body::from(self.body))?;
        let response = self.router.oneshot(request).await?;
        Ok(Answer {
            status: response.status(),
            is_stub: response.extensions().get::<NotBuilt>().is_some(),
            headers: response.headers().clone(),
            packed: None,
            body: to_bytes(response.into_body(), usize::MAX).await?,
        })
    }

    /// Sends the request, and leaves the answer where it is.
    pub(crate) async fn unread(self) -> Result<axum::response::Response> {
        self.unread_on(Haste::default()).await
    }

    /// The same on this connection.
    pub(crate) async fn unread_on(self, connection: Haste) -> Result<axum::response::Response> {
        let mut request = Request::builder().method(self.method).uri(self.uri);
        for (name, value) in self.headers {
            request = request.header(name, value);
        }
        let request = request.extension(connection);
        let request = request.body(Body::from(self.body))?;
        Ok(self.router.oneshot(request).await?)
    }

    /// Sends the request. The answer has to be one that the document knows, and if it is a success, the
    /// request as well.
    ///
    /// It asks for the answer packed as [`Packing`] says and unpacks it, so the body is what the route
    /// wrote. A request that says itself what it accepts is sent as it is, and its answer is not touched.
    pub(crate) async fn send(self) -> Result<Answer> {
        let (path, query) = self.uri.split_once('?').unwrap_or((&self.uri, ""));
        let operation = described::operation(&self.method, path)?;
        let (query, sent) = (query.to_owned(), self.body.clone());
        let says_itself = (self.headers.iter()).any(|(name, _)| *name == header::ACCEPT_ENCODING);
        let packing = if says_itself {
            Packing::Plain
        } else {
            self.packing
        };
        let mut request = Request::builder().method(self.method).uri(self.uri);
        for (name, value) in self.headers {
            request = request.header(name, value);
        }
        // What the answer says of its packing, before that is taken off.
        let came = Arc::new(OnceLock::new());
        let seen = Arc::clone(&came);
        let router = ServiceExt::<Request<Body>>::map_response(self.router, move |it: Response| {
            let packed = it.headers().get(header::CONTENT_ENCODING);
            seen.get_or_init(|| packed.and_then(|it| it.to_str().ok()).map(str::to_owned));
            it
        });
        let unpacking = Decompression::new(router)
            .gzip(packing == Packing::Gzip)
            .br(packing == Packing::Brotli);
        let response = unpacking
            .oneshot(request.body(Body::from(self.body))?)
            .await?;
        let (parts, body) = response.into_parts();
        let answer = Answer {
            status: parts.status,
            is_stub: parts.extensions.get::<NotBuilt>().is_some(),
            headers: parts.headers,
            packed: if says_itself {
                None
            } else {
                came.get().cloned().flatten()
            },
            body: to_bytes(Body::new(body), usize::MAX).await?,
        };
        if let Some(operation) = operation {
            let compared = described::exchange(operation, (&query, &sent), &answer);
            compared.with_context(|| format!("{} {}", operation.method, operation.path))?;
        }
        Ok(answer)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    /// Whether the handler is not written yet.
    pub(crate) is_stub: bool,
    pub(crate) headers: HeaderMap,
    /// How the answer was packed on its way, where [`Call::send`] asked for that: `gzip` or `br`. The body is
    /// unpacked, and the headers no longer say it.
    pub(crate) packed: Option<String>,
    pub(crate) body: Bytes,
}

impl Answer {
    /// The body of a successful answer.
    pub(crate) fn json<T: DeserializeOwned>(&self) -> Result<T> {
        anyhow::ensure!(self.status.is_success(), "unexpected failure: {self:?}");
        serde_json::from_slice(&self.body).with_context(|| format!("unexpected body: {self:?}"))
    }

    /// The body of a failure.
    pub(crate) fn error(&self) -> Result<ApiErrorBody> {
        serde_json::from_slice(&self.body).with_context(|| format!("not an API error: {self:?}"))
    }

    pub(crate) fn refused_as(&self) -> Result<(u16, ApiErrorCode)> {
        Ok((self.status.as_u16(), self.error()?.code))
    }
}
