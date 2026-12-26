//! The event socket of the real server: who gets one, and what real changes do to it. Every signal that
//! a change can send is tested in `src/events/`.

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use axum::http::{HeaderName, StatusCode, header};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::process::Command;
use zettel_api::{ApiErrorBody, ApiErrorCode, TokenScope, WorkspaceEvent};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PASSWORD, PageWorld, World};

#[path = "support/server.rs"]
mod server;
#[path = "../src/events/test_client.rs"]
mod socket;

use server::Server;
use socket::{Client, Heard};

const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
const ROOMY: u32 = 64 * 1024;

struct Rig {
    server: Server,
    world: World,
    pages: PageWorld,
}

impl Rig {
    async fn start() -> Result<Self> {
        let server = Server::start().await?;
        let world = World::create(&server.db).await?;
        Ok(Self {
            pages: PageWorld::create(&server.db, &world.a).await?,
            world,
            server,
        })
    }

    fn address(&self) -> Result<SocketAddr> {
        let address = self.server.base.strip_prefix("http://");
        Ok(address.context("no address")?.parse()?)
    }

    async fn open(&self, headers: &[(HeaderName, &str)]) -> Result<Result<Client, StatusCode>> {
        socket::open(self.address()?, self.world.a.id, headers, ROOMY).await
    }

    /// The person at a browser, who is told what happens from now on.
    async fn ready(&self, actor: &Actor) -> Result<Client> {
        ready(self.address()?, &self.world, actor).await
    }

    async fn send(&self, actor: &Actor, method: Method, path: &str, body: Value) -> Result<()> {
        let request = self.server.client.request(method, self.server.url(path));
        let answer = request
            .header(header::COOKIE, actor.cookie())
            .header(SEC_FETCH_SITE, "same-origin")
            .json(&body)
            .send()
            .await?;
        anyhow::ensure!(answer.status().is_success(), "{path}: {answer:?}");
        Ok(())
    }

    /// The same for a path in workspace A.
    async fn send_in(&self, actor: &Actor, method: Method, rest: &str, body: Value) -> Result<()> {
        let path = format!("/api/workspaces/{}{rest}", self.world.a.id.0);
        self.send(actor, method, &path, body).await
    }
}

async fn ready(server: SocketAddr, world: &World, actor: &Actor) -> Result<Client> {
    let cookie = actor.cookie();
    let headers = [
        (header::COOKIE, cookie.as_str()),
        (SEC_FETCH_SITE, "same-origin"),
    ];
    let opened = socket::open(server, world.a.id, &headers, ROOMY).await?;
    let mut client = opened.ok().context("it was refused")?;
    assert_eq!(client.next().await?, Heard::Event(WorkspaceEvent::Ready));
    Ok(client)
}

#[tokio::test]
async fn only_a_member_on_a_page_of_this_server_gets_a_socket() -> Result<()> {
    let rig = Rig::start().await?;
    let World { a, b, outsider, .. } = &rig.world;
    let own = (header::ORIGIN, "http://localhost:8080");
    let foreign = (header::ORIGIN, "https://evil.test");
    let (member, stranger) = (a.member.cookie(), outsider.cookie());
    let of_b = b.owner.cookie();
    for (headers, status) in [
        (vec![own.clone()], 401),
        (vec![own.clone(), (header::COOKIE, stranger.as_str())], 404),
        (vec![own.clone(), (header::COOKIE, of_b.as_str())], 404),
        (vec![foreign, (header::COOKIE, member.as_str())], 403),
        (vec![(header::COOKIE, member.as_str())], 403),
    ] {
        let refused = rig.open(&headers).await?.err();
        assert_eq!(
            refused.map(|status| status.as_u16()),
            Some(status),
            "{headers:?}"
        );
    }

    let db = &rig.server.db;
    let reader = a.api_token(db, &a.member, TokenScope::Read).await?;
    let confined = a.space_token(db, &a.member, TokenScope::Read, rig.pages.team.id);
    for secret in [reader, confined.await?] {
        let bearer = format!("Bearer {secret}");
        let opened = rig.open(&[(header::AUTHORIZATION, &bearer)]).await?;
        let mut client = opened.ok().context("a program may listen")?;
        assert_eq!(client.next().await?, Heard::Event(WorkspaceEvent::Ready));
    }
    let mut client = rig
        .open(&[own, (header::COOKIE, &member)])
        .await?
        .ok()
        .context("so may a browser")?;
    assert_eq!(client.next().await?, Heard::Event(WorkspaceEvent::Ready));
    drop(client);
    rig.server.stop().await
}

#[tokio::test]
async fn a_request_that_opens_no_socket_is_told_to() -> Result<()> {
    let rig = Rig::start().await?;
    let path = format!("/api/workspaces/{}/events", rig.world.a.id.0);
    let answer = rig.server.client.get(rig.server.url(&path));
    let cookie = rig.world.a.member.cookie();
    let answer = answer.header(header::COOKIE, cookie).send().await?;
    assert_eq!(answer.status(), StatusCode::UPGRADE_REQUIRED);
    assert_eq!(answer.headers()[header::UPGRADE], "websocket");
    let body: ApiErrorBody = answer.json().await?;
    assert_eq!(body.code, ApiErrorCode::BadRequest);
    rig.server.stop().await
}

#[tokio::test]
async fn changes_reach_those_they_concern() -> Result<()> {
    let rig = Rig::start().await?;
    let a = &rig.world.a;
    let mut member = rig.ready(&a.member).await?;
    let mut other_tab = rig.ready(&a.member).await?;
    let mut owner = rig.ready(&a.owner).await?;

    let path = format!("/pages/{}/favorite", rig.pages.root.0);
    let last = json!({ "order": { "to": "last" } });
    rig.send_in(&a.member, Method::PUT, &path, last).await?;
    let name = json!({ "name": "New name" });
    rig.send_in(&a.owner, Method::PATCH, "", name).await?;
    for client in [&mut member, &mut other_tab] {
        let expected = Heard::Event(WorkspaceEvent::FavoritesChanged);
        assert_eq!(client.next().await?, expected);
    }
    for client in [&mut member, &mut other_tab, &mut owner] {
        let expected = Heard::Event(WorkspaceEvent::WorkspaceChanged);
        assert_eq!(client.next().await?, expected);
    }

    let path = format!("/members/{}", a.member.id.0);
    rig.send_in(&a.owner, Method::DELETE, &path, Value::Null)
        .await?;
    for client in [&mut member, &mut other_tab] {
        assert_eq!(client.next().await?, Heard::Closed(4403));
    }
    let expected = Heard::Event(WorkspaceEvent::MembersChanged);
    assert_eq!(owner.next().await?, expected);
    let sure = format!("?confirm={}", a.slug);
    rig.send_in(&a.owner, Method::DELETE, &sure, Value::Null)
        .await?;
    assert_eq!(owner.next().await?, Heard::Closed(4404));
    rig.server.stop().await
}

#[tokio::test]
async fn whoever_is_signed_out_is_told_within_a_second() -> Result<()> {
    let rig = Rig::start().await?;
    let member = &rig.world.a.member;
    let elsewhere = member.elsewhere(rig.server.db.pool()).await?;
    let mut here = rig.ready(member).await?;
    let mut there = rig.ready(&elsewhere).await?;
    let path = format!("/api/me/sessions/{}", elsewhere.session.0);
    let before = Instant::now();
    rig.send(member, Method::DELETE, &path, Value::Null).await?;
    assert_eq!(there.next().await?, Heard::Closed(4401));
    let took = before.elapsed();
    assert!(took < Duration::from_secs(1), "{took:?}");

    // The browser that changes the password comes back with its new cookie. A copy of the old one does not.
    let mut there = rig
        .ready(&member.elsewhere(rig.server.db.pool()).await?)
        .await?;
    let passwords = json!({
        "current": PASSWORD,
        "new": "a better horse battery",
    });
    rig.send(member, Method::PUT, "/api/me/password", passwords)
        .await?;
    assert_eq!(here.next().await?, Heard::Closed(1012));
    assert_eq!(there.next().await?, Heard::Closed(4401));
    let cookie = member.cookie();
    let copied = [
        (header::COOKIE, cookie.as_str()),
        (SEC_FETCH_SITE, "same-origin"),
    ];
    let refused = rig.open(&copied).await?.err();
    assert_eq!(refused, Some(StatusCode::UNAUTHORIZED));
    rig.server.stop().await
}

#[tokio::test]
async fn one_account_has_40_sockets_and_gets_a_place_back() -> Result<()> {
    let rig = Rig::start().await?;
    let member = &rig.world.a.member;
    let mut open = Vec::new();
    for _ in 0..40 {
        open.push(rig.ready(member).await?);
    }
    let cookie = member.cookie();
    let headers = [
        (header::COOKIE, cookie.as_str()),
        (SEC_FETCH_SITE, "same-origin"),
    ];
    let refused = rig.open(&headers).await?.err();
    assert_eq!(refused, Some(StatusCode::TOO_MANY_REQUESTS));
    rig.ready(&rig.world.a.owner).await?;
    open.pop();
    let again = async {
        while rig.open(&headers).await?.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        anyhow::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(10), again).await??;
    rig.server.stop().await
}

/// Runs the real binary, with a browser that has the page open and one that sleeps.
#[cfg(unix)]
#[tokio::test]
async fn a_server_that_is_told_to_stop_takes_leave_of_its_sockets() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let mut server = Command::new(env!("CARGO_BIN_EXE_zettel"))
        .env_clear()
        .env("DATABASE_URL", db.url())
        .env("ZETTEL_BIND", "127.0.0.1:0")
        // Over HTTPS the session cookie has another name.
        .env("ZETTEL_PUBLIC_URL", "http://localhost:8080")
        .env("RUST_LOG", "info")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut log = BufReader::new(server.stdout.take().context("no log")?).lines();
    let address = loop {
        let line = log.next_line().await?.context("it did not start")?;
        if let Some((_, address)) = line.split_once("listening addr=") {
            break address.trim().parse()?;
        }
    };
    let mut client = ready(address, &world, &world.a.member).await?;
    let _asleep = ready(address, &world, &world.a.owner).await?;

    let before = Instant::now();
    let pid = server.id().context("it has ended")?.to_string();
    let told = Command::new("kill").args(["-TERM", &pid]).status().await?;
    assert!(told.success());
    assert_eq!(client.next().await?, Heard::Closed(1001));
    let ended = tokio::time::timeout(Duration::from_secs(10), server.wait()).await??;
    let took = before.elapsed();
    assert!(ended.success(), "{ended:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
    db.close().await
}

/// An account has six places for what is under way. A socket has its answer once it is open, so it holds none:
/// ten tabs must not keep somebody from saving. The socket of a page passes the same way.
#[tokio::test]
async fn open_sockets_leave_an_account_its_places() -> Result<()> {
    let rig = Rig::start().await?;
    let ana = &rig.world.a.member;
    let mut open = Vec::new();
    for _ in 0..10 {
        open.push(rig.ready(ana).await?);
    }
    let rest = format!("/pages/{}", rig.pages.root.0);
    let edit = json!({ "edit": "set_title", "title": "Still here" });
    rig.send_in(ana, Method::PATCH, &rest, edit).await?;
    drop(open);
    rig.server.stop().await
}
