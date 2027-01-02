//! A provider of language models for tests, on a free port of 127.0.0.1. No model is behind it.
//!
//! It speaks the Messages API of Anthropic, chat completions and `/embeddings`, asks for its key like a real one, and writes down
//! what it gets. Offered tools that find and read pages, it searches for what it was asked, reads the first page that
//! was found, asks it for its rows if it is a database, and answers with the beginning of what it got, unless a [script](MockModels::script) says something else. Told to [misbehave](MockModels::misbehave), it does so with every answer from then on.

mod answers;
mod reads;
mod vectors;

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context as _, Result};
use axum::Router;
use axum::body::{Bytes, to_bytes};
use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::response::Response;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::answers::Asked;
use crate::vectors::Meaning;
pub use crate::vectors::Spoiled;

/// The key that it asks for.
pub const KEY: &str = "sk-made-up-for-tests-0123456789";

/// Its one model that uses tools.
pub const MODEL: &str = "made-up-large";
/// One that uses none, and answers all the same.
pub const WITHOUT_TOOLS: &str = "made-up-small";
/// One that forgets the beginning of a long text, and does not say so.
pub const FORGETFUL: &str = "made-up-forgetful";
/// The one that says what a text means, as numbers. It is in no list of its models.
pub const MEANING: &str = "made-up-meaning";
/// So many numbers it gives for a text.
pub const NUMBERS: usize = 256;

/// One request that it got.
#[derive(Debug, Clone)]
pub struct Got {
    /// Method and path.
    pub route: String,
    pub headers: HeaderMap,
    /// `null` for none.
    pub body: Value,
}

/// What it does in place of an honest answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Misbehaviour {
    /// Never begins to answer.
    Hang,
    /// Refuses with this status, and repeats the key that it was sent.
    Refuse(u16),
    /// Sends whoever asks on to another address.
    Redirect(String),
    /// Something that is not JSON, in the form of an answer.
    Nonsense,
    /// The beginning of an answer, and then the connection breaks.
    BreakOff,
    /// An answer that goes on for ever.
    Endless,
    /// One line without an end.
    LongLine,
    /// A failure in the middle of an answer that began well.
    FailInside,
    /// Begins an answer, and never goes on.
    Pause,
    /// Knows only `max_tokens`, and no way to ask for the count of the tokens, as older programs do.
    OnlyMaxTokens,
    /// Refuses an answer that may have more tokens than this.
    AtMost(u32),
}

/// What a model does in one answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Call {
        name: String,
        input: Value,
    },
    Say(String),
    /// It says this, and has written as much as it may.
    CutOff(String),
    /// It would not answer.
    Decline,
}

#[derive(Debug)]
struct Shared {
    needs_key: bool,
    misbehaviour: Mutex<Option<Misbehaviour>>,
    got: Mutex<Vec<Got>>,
    script: Mutex<VecDeque<Step>>,
    door: Mutex<Option<Arc<Semaphore>>>,
    held: AtomicUsize,
    meaning: Mutex<Meaning>,
}

/// A running provider. Dropping it stops it.
#[derive(Debug)]
pub struct MockModels {
    shared: Arc<Shared>,
    address: SocketAddr,
    _server: JoinSet<std::io::Result<()>>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MockModels {
    /// One that asks for [`KEY`].
    ///
    /// # Errors
    ///
    /// Fails without a free port.
    pub async fn start() -> Result<Self> {
        Self::start_as(true).await
    }

    /// One that asks for no key, as at home.
    ///
    /// # Errors
    ///
    /// Fails without a free port.
    pub async fn start_without_a_key() -> Result<Self> {
        Self::start_as(false).await
    }

    async fn start_as(needs_key: bool) -> Result<Self> {
        let shared = Arc::new(Shared {
            needs_key,
            misbehaviour: Mutex::default(),
            got: Mutex::default(),
            script: Mutex::default(),
            door: Mutex::default(),
            held: AtomicUsize::new(0),
            meaning: Mutex::default(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.context("no port")?;
        let address = listener.local_addr()?;
        let app = Router::new()
            .fallback(answer)
            .with_state(Arc::clone(&shared));
        let mut server = JoinSet::new();
        server.spawn(async move { axum::serve(listener, app).await });
        Ok(Self {
            shared,
            address,
            _server: server,
        })
    }

    /// Where it is, for chat completions: `http://127.0.0.1:<port>/v1`.
    #[must_use]
    pub fn address(&self) -> String {
        format!("{}/v1", self.origin())
    }

    /// Where it is, for the Messages API.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("http://{}", self.address)
    }

    pub fn misbehave(&self, how: impl Into<Option<Misbehaviour>>) {
        *lock(&self.shared.misbehaviour) = how.into();
    }

    /// What it does in its next answers, one after the other. A request that it refuses uses up none. After the
    /// last one it goes by itself again.
    pub fn script(&self, steps: impl IntoIterator<Item = Step>) {
        lock(&self.shared.script).extend(steps);
    }

    /// From now on [`MEANING`] gives so many numbers for a text, as another model would.
    pub fn give_numbers(&self, size: usize) {
        lock(&self.shared.meaning).size = size;
    }

    /// From now on [`MEANING`] reads so many words of a text, and leaves out the rest without a word about it.
    pub fn read_words(&self, words: usize) {
        lock(&self.shared.meaning).reads = words;
    }

    /// These words mean the same to [`MEANING`].
    pub fn mean_the_same(&self, words: &[&str]) {
        lock(&self.shared.meaning).mean_the_same(words);
    }

    /// Behind the name [`MEANING`] is another model from now on, which gives as many numbers.
    pub fn exchange(&self) {
        lock(&self.shared.meaning).series += 1;
    }

    /// From now on [`MEANING`] gives numbers in which no text has anything in common with another one.
    pub fn mean_nothing(&self) {
        lock(&self.shared.meaning).is_senseless = true;
    }

    /// [`MEANING`] wants this in front of a question and of a page from now on, and makes little of a text without it.
    pub fn want_in_front(&self, question: &str, page: &str) {
        lock(&self.shared.meaning).wants = Some((question.to_owned(), page.to_owned()));
    }

    /// No two answers of [`MEANING`] are quite the same from now on.
    pub fn tremble(&self) {
        lock(&self.shared.meaning).trembles = Some(0);
    }

    /// What [`MEANING`] does from now on with whatever is sent together with a text with this word. `None`: nothing of its own.
    pub fn spoil(&self, how: Option<(&str, Spoiled)>) {
        let how = how.map(|(word, how)| (word.to_owned(), how));
        lock(&self.shared.meaning).spoiled = how;
    }

    /// From now on it writes down what it is asked, and answers only when it is [let go](MockModels::let_go).
    pub fn hold(&self) {
        *lock(&self.shared.door) = Some(Arc::new(Semaphore::new(0)));
    }

    /// Answers one request, the one that is held or the next one.
    pub fn let_go(&self) {
        if let Some(door) = &*lock(&self.shared.door) {
            door.add_permits(1);
        }
    }

    /// Answers whatever is held, and holds nothing from now on.
    pub fn let_go_of_all(&self) {
        if let Some(door) = lock(&self.shared.door).take() {
            door.close();
        }
    }

    /// How many requests are held at this moment.
    #[must_use]
    pub fn held(&self) -> usize {
        self.shared.held.load(Ordering::SeqCst)
    }

    /// Every request so far.
    #[must_use]
    pub fn got(&self) -> Vec<Got> {
        lock(&self.shared.got).clone()
    }
}

async fn answer(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body: Bytes = to_bytes(body, 64 << 20).await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let route = format!("{} {}", parts.method, parts.uri.path());
    lock(&shared.got).push(Got {
        route: route.clone(),
        headers: parts.headers.clone(),
        body: body.clone(),
    });
    let door = lock(&shared.door).clone();
    if let Some(door) = door {
        shared.held.fetch_add(1, Ordering::SeqCst);
        if let Ok(place) = door.acquire().await {
            place.forget();
        }
        shared.held.fetch_sub(1, Ordering::SeqCst);
    }
    let how = lock(&shared.misbehaviour).clone();
    let meaning = {
        let mut meaning = lock(&shared.meaning);
        meaning.trembles = meaning.trembles.map(|times| times + 1);
        meaning.clone()
    };
    let step = || lock(&shared.script).pop_front();
    let asked = Asked {
        route: &route,
        headers: &parts.headers,
        body: &body,
    };
    answers::answer(asked, shared.needs_key, how, &meaning, step).await
}
