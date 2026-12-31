use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{self, Poll};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::middleware::from_fn_with_state;
use axum::response::IntoResponse as _;
use axum::routing::get;
use axum::{Extension, Router};
use hyper::body::Frame;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tower::ServiceExt as _;
use zettel_api::{ApiTokenSecret, TokenScope};
use zettel_db::{Db, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use super::*;
use crate::Config;

/// A server whose routes do not answer before they are told to, but for the download.
#[derive(Clone)]
struct Slow {
    app: Router,
    state: AppState,
    entered: Arc<AtomicUsize>,
    leave: Arc<Semaphore>,
}

/// Where the requests are that a test has sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Requests {
    /// How many have reached a handler.
    entered: usize,
    /// How many have a turn or wait for one. A request has reached its handler as soon as it has its turn.
    in_line: usize,
}

/// An answer that never ends.
async fn endless() -> Body {
    Body::from_stream(futures_util::stream::pending::<Result<Vec<u8>, Infallible>>())
}

impl Slow {
    fn new(state: &AppState) -> Self {
        let entered = Arc::new(AtomicUsize::new(0));
        let leave = Arc::new(Semaphore::new(0));
        let handler = {
            let (entered, leave) = (Arc::clone(&entered), Arc::clone(&leave));
            async move || {
                entered.fetch_add(1, Ordering::SeqCst);
                let left = leave.acquire().await.map(|permit| permit.forget());
                format!("{}", left.is_ok())
            }
        };
        let upload = {
            let handler = handler.clone();
            async move |place: Place| {
                place.give_back();
                handler().await
            }
        };
        let app = Router::new()
            .route("/api/slow", get(handler))
            .route("/api/upload", get(upload))
            .route("/api/download", get(endless))
            .layer(from_fn_with_state(state.clone(), admit));
        Self {
            app,
            state: state.clone(),
            entered,
            leave,
        }
    }

    /// Sends a request that goes on until [`Slow::leave`] lets it go.
    fn send(&self, sent: &mut JoinSet<StatusCode>, who: &Shown) {
        let (app, request) = (self.app.clone(), who.get("/api/slow"));
        sent.spawn(async move {
            let Ok(answer) = app.oneshot(request).await;
            answer.status()
        });
    }

    fn requests(&self) -> Requests {
        let turns = &self.state.limits().callers.turns;
        Requests {
            entered: self.entered.load(Ordering::SeqCst),
            in_line: turns.in_line(|lane| matches!(lane, Lane::Account(_))),
        }
    }

    /// Waits until so many requests have reached a handler, and so many have a turn or wait for one. Every
    /// request that was sent is one of them then, so nobody else comes.
    async fn has(&self, entered: usize, in_line: usize) -> Result<()> {
        let expected = Requests { entered, in_line };
        let what = "the requests are where they belong";
        zettel_test_support::until_equal(what, &expected, async || Ok(self.requests())).await
    }
}

/// A header that proves who somebody is.
#[derive(Clone)]
struct Shown(header::HeaderName, String);

impl Shown {
    fn cookie(actor: &Actor) -> Self {
        Self(header::COOKIE, actor.cookie())
    }

    fn token(secret: &str) -> Self {
        Self(header::AUTHORIZATION, format!("Bearer {secret}"))
    }

    fn get(&self, uri: &str) -> Request<Body> {
        let Self(name, value) = self;
        let request = Request::get(uri).header(name, value);
        request.body(Body::empty()).expect("a request")
    }
}

async fn server() -> Result<(TestDb, World, AppState)> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let state = AppState::new(Db::from_pool(db.pool().clone()), Config::for_tests());
    Ok((db, world, state))
}

/// What takes minutes for a person with a slow connection. The answer to a download has begun, and an upload
/// gives its place back itself. `tests/events.rs` has the same for sockets.
#[tokio::test]
async fn an_upload_and_a_download_take_no_place_for_long() -> Result<()> {
    let (db, world, state) = server().await?;
    let slow = Slow::new(&state);
    let app = slow.app.clone();
    let member = Shown::cookie(&world.a.member);
    // More than there are places, and all of them go on.
    let mut going_on = JoinSet::new();
    for _ in 0..2 * PER_ACCOUNT.running {
        let (app, request) = (app.clone(), member.get("/api/upload"));
        going_on.spawn(async move { app.oneshot(request).await.map(|_| ()) });
    }
    // Each has given its place back.
    slow.has(2 * PER_ACCOUNT.running, 0).await?;
    let mut answers = Vec::new();
    for _ in 0..2 * PER_ACCOUNT.running {
        let answer = app.clone().oneshot(member.get("/api/download")).await?;
        ensure!(answer.status() == StatusCode::OK, "{answer:?}");
        answers.push(answer);
    }
    ensure!(going_on.try_join_next().is_none(), "an upload has ended");
    // Somebody who gives nothing back has the usual places, and no more.
    let mut sent = JoinSet::new();
    for _ in 0..2 * PER_ACCOUNT.running {
        slow.send(&mut sent, &member);
    }
    slow.has(3 * PER_ACCOUNT.running, 2 * PER_ACCOUNT.running)
        .await?;
    db.close().await
}

/// A second token or a cookie does not get more, and nobody else gets less.
#[tokio::test]
async fn all_that_an_account_signs_in_with_has_the_same_places() -> Result<()> {
    let (db, world, state) = server().await?;
    let (a, member) = (&world.a, &world.a.member);
    let one = Shown::token(&a.api_token(&db, member, TokenScope::Read).await?);
    let other = Shown::token(&a.api_token(&db, member, TokenScope::Read).await?);
    let elsewhere = member.elsewhere(db.pool()).await?;
    let slow = Slow::new(&state);
    let mut sent = JoinSet::new();

    for who in [&one, &other, &one, &other, &one] {
        slow.send(&mut sent, who);
    }
    slow.has(3, 5).await?;
    // The person has the rest, in all browsers together.
    for who in [member, &elsewhere, member, &elsewhere, member] {
        slow.send(&mut sent, &Shown::cookie(who));
    }
    slow.has(6, 10).await?;
    slow.send(&mut sent, &Shown::cookie(&a.admin));
    slow.has(7, 11).await?;

    slow.leave.add_permits(100);
    while let Some(status) = sent.join_next().await {
        assert_eq!(status?, StatusCode::OK, "whoever waited comes later");
    }
    assert_eq!(slow.entered.load(Ordering::SeqCst), 11);
    db.close().await
}

/// However many of their own programs run and wait.
#[tokio::test]
async fn a_person_never_waits_for_their_own_programs() -> Result<()> {
    let (db, world, state) = server().await?;
    let member = &world.a.member;
    let mut programs = Vec::new();
    for _ in 0..3 {
        let secret = world.a.api_token(&db, member, TokenScope::Read);
        programs.push(Shown::token(&secret.await?));
    }
    let slow = Slow::new(&state);
    let mut sent = JoinSet::new();
    for program in &programs {
        slow.send(&mut sent, program);
    }
    slow.has(3, 3).await?;
    for program in programs.iter().cycle().take(PER_PROGRAMS.waiting) {
        slow.send(&mut sent, program);
    }
    slow.has(3, 3 + PER_PROGRAMS.waiting).await?;
    let full = slow.app.clone().oneshot(programs[0].get("/api/slow"));
    assert_eq!(full.await?.status(), StatusCode::TOO_MANY_REQUESTS);

    let app = crate::router(state);
    let click = app.oneshot(Shown::cookie(member).get("/api/me/sessions"));
    let click = tokio::time::timeout(Duration::from_secs(1), click).await;
    let click = click.context("the person waits for their programs")??;
    assert_eq!(click.status(), StatusCode::OK);
    slow.has(3, 3 + PER_PROGRAMS.waiting).await?;
    sent.shutdown().await;
    db.close().await
}

/// A body that never comes, and never ends. It counts itself when somebody asks for it first.
struct Endless {
    asked_for: Arc<AtomicUsize>,
    is_counted: bool,
}

impl hyper::body::Body for Endless {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut task::Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        if !self.is_counted {
            self.is_counted = true;
            self.asked_for.fetch_add(1, Ordering::SeqCst);
        }
        Poll::Pending
    }
}

/// Otherwise a few requests would lock everybody out who comes to that address with a new session.
#[tokio::test]
async fn a_made_up_secret_has_no_place_once_nobody_has_it() -> Result<()> {
    let (db, world, state) = server().await?;
    let app = crate::router(state);
    let mut sent = JoinSet::new();
    let asked_for = Arc::new(AtomicUsize::new(0));
    let made_up = 2 * PER_STRANGERS.running;
    for n in 0..u8::try_from(made_up)? {
        let secret = SessionSecret::from_bytes(&[n; 32]);
        let request = Request::post("/api/auth/login")
            .header(
                header::COOKIE,
                format!("zettel_session={}", secret.expose()),
            )
            .header(header::CONTENT_TYPE, "application/json")
            .header("sec-fetch-site", "same-origin")
            .body(Body::new(Endless {
                asked_for: Arc::clone(&asked_for),
                is_counted: false,
            }))?;
        sent.spawn(app.clone().oneshot(request));
    }
    // All of them are asked about, and then wait for their body.
    let what = "the handler waits for the body of each";
    zettel_test_support::until_equal(
        what,
        &made_up,
        async || Ok(asked_for.load(Ordering::SeqCst)),
    )
    .await?;
    assert!(sent.try_join_next().is_none(), "one has an answer");

    let newcomer = Shown::cookie(&world.a.member);
    let answer = app.oneshot(newcomer.get("/api/me/sessions"));
    let answer = tokio::time::timeout(Duration::from_secs(1), answer).await;
    let answer = answer.context("a new session waits for made-up ones")??;
    assert_eq!(answer.status(), StatusCode::OK);
    sent.shutdown().await;
    db.close().await
}

/// Whoever fills the queue of their address leaves the others alone.
#[tokio::test]
async fn new_secrets_wait_for_those_of_their_own_address_only() -> Result<()> {
    let callers = Callers::default();
    let at = |ip: &str| -> Result<Client> {
        Ok(Client {
            ip: Some(ip.parse()?),
            user_agent: None,
        })
    };
    let (busy, other) = (at("192.0.2.1")?, at("192.0.2.2")?);
    let mut asking = Vec::new();
    for _ in 0..PER_STRANGERS.running {
        asking.push(callers.stranger(&busy).await?);
    }
    let a_moment = Duration::from_millis(50);
    let next = tokio::time::timeout(a_moment, callers.stranger(&busy));
    assert!(next.await.is_err(), "it did not wait");
    tokio::time::timeout(a_moment, callers.stranger(&other)).await??;
    // They have waited as long as anybody does, because the database is slow and not because they ask too often.
    tokio::time::pause();
    let missed = callers.stranger(&busy).await.err().context("a turn")?;
    let missed = missed.into_response();
    assert_eq!(missed.status(), StatusCode::SERVICE_UNAVAILABLE);
    Ok(())
}

/// What is remembered says who waits. Who somebody is, the database says, each time.
#[tokio::test]
async fn what_is_remembered_lets_nobody_in() -> Result<()> {
    let (db, world, state) = server().await?;
    let (a, member, admin) = (&world.a, &world.a.member, &world.a.admin);
    let secret = a.api_token(&db, member, TokenScope::Read).await?;
    let program = Shown::token(&secret);
    let browser = Shown::cookie(member);
    let app = crate::router(state.clone());
    let ask = async |who: &Shown, uri: &str| {
        let answer = app.clone().oneshot(who.get(uri)).await?;
        let status = answer.status();
        let body = to_bytes(answer.into_body(), usize::MAX).await?;
        anyhow::Ok((status, String::from_utf8_lossy(&body).into_owned()))
    };
    let known = || {
        let known = state.limits().callers.known.lock();
        known.values().all(|(known, _)| known.user == member.id) && known.len() == 2
    };
    for (who, uri) in [(&program, "/api/token"), (&browser, "/api/session")] {
        let (_, body) = ask(who, uri).await?;
        assert!(body.contains(&member.id.0.to_string()), "{body}");
    }
    assert!(known());

    // Both belong to somebody else now, and the map is wrong about them.
    let theirs = [member.id.0.to_string(), admin.id.0.to_string()];
    let [from, to] = [&*theirs[0], &*theirs[1]];
    db.run(
        "UPDATE api_tokens SET user_id = $2::uuid WHERE user_id = $1::uuid",
        &[from, to],
    )
    .await?;
    db.run(
        "UPDATE sessions SET user_id = $2::uuid WHERE user_id = $1::uuid",
        &[from, to],
    )
    .await?;
    assert!(known());
    for (who, uri) in [(&program, "/api/token"), (&browser, "/api/session")] {
        let (_, body) = ask(who, uri).await?;
        assert!(body.contains(to) && !body.contains(from), "{body}");
    }

    db.run("DELETE FROM api_tokens", &[]).await?;
    db.run("DELETE FROM sessions", &[]).await?;
    assert!(known());
    for (who, uri) in [(&program, "/api/token"), (&browser, "/api/me/sessions")] {
        let (status, body) = ask(who, uri).await?;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    }
    db.close().await
}

#[tokio::test]
async fn whoever_finds_no_room_to_wait_is_told_when_to_come_back() -> Result<()> {
    let (db, world, state) = server().await?;
    let who = Shown::cookie(&world.a.member);
    let slow = Slow::new(&state);
    let mut sent = JoinSet::new();
    // The first one is the only one that the database is asked about.
    slow.send(&mut sent, &who);
    slow.has(1, 1).await?;
    for _ in 1..PER_ACCOUNT.running + PER_ACCOUNT.waiting {
        slow.send(&mut sent, &who);
    }
    slow.has(
        PER_ACCOUNT.running,
        PER_ACCOUNT.running + PER_ACCOUNT.waiting,
    )
    .await?;
    let answer = slow.app.clone().oneshot(who.get("/api/slow")).await?;
    assert_eq!(answer.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.headers()[header::RETRY_AFTER], "1");
    sent.shutdown().await;
    db.close().await
}

/// Whoever is around the application holds a turn while it asks for more inside.
#[tokio::test]
async fn a_request_from_inside_does_not_wait_for_itself() -> Result<()> {
    let (db, world, state) = server().await?;
    let secret = world.a.api_token(&db, &world.a.member, TokenScope::Read);
    let who = Shown::token(&secret.await?);
    let slow = Slow::new(&state);
    let mut sent = JoinSet::new();
    for _ in 0..PER_PROGRAMS.running + 1 {
        slow.send(&mut sent, &who);
    }
    slow.has(PER_PROGRAMS.running, PER_PROGRAMS.running + 1)
        .await?;
    let inside = Slow {
        app: slow.app.clone().layer(Extension(Channel::Mcp)),
        ..slow.clone()
    };
    // It has no turn, and needs none.
    inside.send(&mut sent, &who);
    slow.has(PER_PROGRAMS.running + 1, PER_PROGRAMS.running + 1)
        .await?;
    let from_outside = Slow {
        app: slow.app.clone().layer(Extension(Channel::Rest)),
        ..slow.clone()
    };
    from_outside.send(&mut sent, &who);
    slow.has(PER_PROGRAMS.running + 1, PER_PROGRAMS.running + 2)
        .await?;
    sent.shutdown().await;
    db.close().await
}

/// Takes every connection there is, so that whoever needs one waits.
async fn without_connections(db: &TestDb) -> Result<Vec<impl Sized + use<>>> {
    let mut taken = Vec::new();
    for _ in 0..db.pool().options().get_max_connections() {
        taken.push(db.pool().acquire().await?);
    }
    Ok(taken)
}

/// Also where a token gets nowhere anyway, and with 600 requests, which is what a token has.
#[tokio::test]
async fn a_token_that_is_over_its_limit_never_gets_to_the_database() -> Result<()> {
    let (db, world, state) = server().await?;
    let a = &world.a;
    let secret = a.api_token(&db, &a.member, TokenScope::Read).await?;
    let who = Shown::token(&secret);
    let app = crate::router(state.clone());
    let workspace = format!("/api/workspaces/{}", a.id.0);
    let first = app.clone().oneshot(who.get(&workspace)).await?;
    assert_eq!(first.status(), StatusCode::OK);

    let secret = ApiTokenSecret::try_from(secret)?;
    let hash = *SecretHash::of(&secret)
        .as_bytes()
        .first_chunk()
        .context("a hash")?;
    let known = state.limits().callers.known.find(&hash, Instant::now());
    let token = known.and_then(|known| known.token);
    let token = token.context("not known")?.id;
    let mut counted = 1;
    while state.limits().token(token).is_ok() {
        counted += 1;
        ensure!(counted < 5000, "there is no limit");
    }
    assert!(counted >= 600, "{counted}");

    state.limits().exhaust(token);
    let taken = without_connections(&db).await?;
    for uri in [workspace.as_str(), "/api/me/sessions", "/api/token"] {
        let answer = app.clone().oneshot(who.get(uri));
        let answer = tokio::time::timeout(Duration::from_secs(1), answer).await;
        let answer = answer.with_context(|| format!("{uri} waits for the database"))??;
        assert_eq!(answer.status(), StatusCode::TOO_MANY_REQUESTS, "{uri}");
        assert!(answer.headers().contains_key(header::RETRY_AFTER), "{uri}");
    }
    drop(taken);
    db.close().await
}

/// Once, however often the handler looks the token up.
#[tokio::test]
async fn a_request_counts_once_wherever_it_goes() -> Result<()> {
    let (db, world, state) = server().await?;
    let a = &world.a;
    let secret = a.api_token(&db, &a.member, TokenScope::Read).await?;
    let who = Shown::token(&secret);
    let app = crate::router(state.clone());
    app.clone().oneshot(who.get("/api/token")).await?;
    let known = state.limits().callers.known.lock().values().next().copied();
    let token = known
        .and_then(|(known, _)| known.token)
        .context("not known")?
        .id;
    // So many that none of them come back meanwhile.
    for _ in 0..400 {
        state.limits().token(token)?;
    }
    let events = format!("/api/workspaces/{}/events", a.id.0);
    for uri in ["/api/token", "/api/me/sessions", "/api/health", &events] {
        let before = state
            .limits()
            .token_is_full_at(token)
            .context("no bucket")?;
        app.clone().oneshot(who.get(uri)).await?;
        let after = state
            .limits()
            .token_is_full_at(token)
            .context("no bucket")?;
        assert_eq!(after - before, Duration::from_millis(50), "{uri}");
    }
    db.close().await
}

#[tokio::test]
async fn a_secret_that_nobody_has_is_not_remembered_and_one_that_ended_is_forgotten() -> Result<()>
{
    let (db, world, state) = server().await?;
    let app = crate::router(state.clone());
    let remembered = || state.limits().callers.known.lock().len();
    for n in 0..20 {
        let secret = SessionSecret::from_bytes(&[n; 32]);
        let cookie = Shown(
            header::COOKIE,
            format!("zettel_session={}", secret.expose()),
        );
        let made_up = Shown::token(ApiTokenSecret::from_bytes(&[n; 32]).expose());
        for who in [cookie, made_up] {
            let answer = app.clone().oneshot(who.get("/api/me/sessions")).await?;
            assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        }
    }
    assert_eq!(remembered(), 0);

    let who = Shown::cookie(&world.a.member);
    let answer = app.clone().oneshot(who.get("/api/me/sessions")).await?;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(remembered(), 1);
    db.run("DELETE FROM sessions", &[]).await?;
    let answer = app.clone().oneshot(who.get("/api/me/sessions")).await?;
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(remembered(), 0);
    db.close().await
}

/// Its handler answers without one, with a cookie as well.
#[tokio::test]
async fn whoever_shows_a_cookie_hears_that_the_database_is_gone() -> Result<()> {
    let (db, world, state) = server().await?;
    let who = Shown::cookie(&world.a.member);
    let app = crate::router(state.clone());
    db.pool().close().await;
    let health = app.clone().oneshot(who.get("/api/health")).await?;
    assert_eq!(health.status(), StatusCode::OK);
    let sessions = app.oneshot(who.get("/api/me/sessions")).await?;
    assert_eq!(sessions.status(), StatusCode::SERVICE_UNAVAILABLE);
    Ok(())
}

#[test]
fn the_secret_that_was_not_used_for_the_longest_time_is_forgotten_first() {
    let known = KnownSecrets::default();
    let now = Instant::now();
    let hash = |n: usize| {
        let mut hash = [0; 32];
        hash[..8].copy_from_slice(&n.to_le_bytes());
        hash
    };
    let caller = Known {
        user: UserId::generate(),
        token: None,
    };
    let second = |n: usize| now + Duration::from_secs(n as u64);
    for n in 0..MAX_KNOWN {
        known.remember(hash(n), caller, second(n));
    }
    assert_eq!(known.find(&hash(0), second(MAX_KNOWN)), Some(caller));
    known.remember(hash(MAX_KNOWN), caller, second(MAX_KNOWN + 1));
    // It is there already, so nobody has to go.
    known.remember(hash(MAX_KNOWN), caller, second(MAX_KNOWN + 2));
    assert_eq!(known.lock().len(), MAX_KNOWN);
    assert_eq!(known.find(&hash(0), now), Some(caller), "it was used");
    assert_eq!(known.find(&hash(1), now), None);
    assert_eq!(known.find(&hash(2), now), Some(caller));
}
