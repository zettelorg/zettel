//! The event socket of the real server: who gets one, and what real changes do to it. Every signal that
//! a change can send is tested in `src/events/`.

use std::net::SocketAddr;
use std::time::{Duration, Instant};
use zettel_test_support::until;

use anyhow::{Context as _, Result};
use axum::http::{HeaderName, StatusCode, header};
use reqwest::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorBody, ApiErrorCode, TokenScope, WorkspaceEvent};
use zettel_test_support::fixtures::{Actor, PASSWORD, PageWorld, World};
use zettel_test_support::socket::{self, Client, Heard};

#[path = "support/server.rs"]
mod server;

use server::Server;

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

/// Everything that a socket hears up to the change of `marked`, without that.
async fn heard_before(client: &mut Client, marked: &WorkspaceEvent) -> Result<Vec<WorkspaceEvent>> {
    let mut heard = Vec::new();
    loop {
        let Heard::Event(event) = client.next().await? else {
            anyhow::bail!("the socket ended after {heard:?}");
        };
        if event == *marked {
            return Ok(heard);
        }
        heard.push(event);
    }
}

/// A comment changes the inbox of whoever it is for, and they hear that in every tab of that workspace.
/// Nobody else hears of an inbox: not who wrote, not somebody who reads the page and is not meant, not the
/// same person in their other workspace, and not their program for one space, which hears of the page alone.
#[tokio::test]
async fn an_inbox_that_changes_is_told_to_its_person_alone() -> Result<()> {
    let rig = Rig::start().await?;
    let World { a, b, both, .. } = &rig.world;
    let root = rig.pages.root;
    let mut member = rig.ready(&a.member).await?;
    let mut other_tab = rig.ready(&a.member).await?;
    let mut owner = rig.ready(&a.owner).await?;
    let mut admin = rig.ready(&a.admin).await?;
    let mut here = rig.ready(both).await?;
    let cookie = both.cookie();
    let headers = [
        (header::COOKIE, cookie.as_str()),
        (SEC_FETCH_SITE, "same-origin"),
    ];
    let there = socket::open(rig.address()?, b.id, &headers, ROOMY).await?;
    let mut there = there.ok().context("it was refused")?;
    assert_eq!(there.next().await?, Heard::Event(WorkspaceEvent::Ready));
    let team = rig.pages.team.id;
    let secret = a.space_token(&rig.server.db, &a.member, TokenScope::Read, team);
    let bearer = format!("Bearer {}", secret.await?);
    let program = rig.open(&[(header::AUTHORIZATION, &bearer)]).await?;
    let mut program = program.ok().context("a program may listen")?;
    assert_eq!(program.next().await?, Heard::Event(WorkspaceEvent::Ready));

    let mention = |person: &Actor| json!({ "type": "mention", "id": null, "user_id": person.id.0 });
    let text = json!([mention(&a.member), mention(both)]);
    let new = json!({ "target": { "on": "page" }, "text": text });
    let threads = format!("/pages/{}/threads", root.0);
    rig.send_in(&a.owner, Method::POST, &threads, new).await?;
    // What everybody in the first workspace hears next, and what is heard in the other one.
    let title = json!({ "edit": "set_title", "title": "Later" });
    let child = format!("/pages/{}", rig.pages.child.0);
    rig.send_in(&a.owner, Method::PATCH, &child, title).await?;
    let name = json!({ "name": "New name" });
    let other = format!("/api/workspaces/{}", b.id.0);
    rig.send(&b.owner, Method::PATCH, &other, name).await?;

    let page = WorkspaceEvent::PagesChanged {
        page_ids: vec![root],
    };
    let marked = WorkspaceEvent::PagesChanged {
        page_ids: vec![rig.pages.child],
    };
    let told = [page.clone(), WorkspaceEvent::InboxChanged];
    for client in [&mut member, &mut other_tab, &mut here] {
        let mut heard = heard_before(client, &marked).await?;
        heard.sort_by_key(|event| *event == WorkspaceEvent::InboxChanged);
        assert_eq!(heard, told);
    }
    for client in [&mut owner, &mut admin, &mut program] {
        assert_eq!(
            heard_before(client, &marked).await?,
            std::slice::from_ref(&page)
        );
    }
    let elsewhere = heard_before(&mut there, &WorkspaceEvent::WorkspaceChanged).await?;
    assert_eq!(elsewhere, []);
    rig.server.stop().await
}

/// A page is public or not for whoever can open it, and so they are the ones who hear that this has changed.
#[tokio::test]
async fn a_public_link_is_told_to_whoever_can_open_what_it_shows_and_to_nobody_else() -> Result<()>
{
    let rig = Rig::start().await?;
    let (a, pages) = (&rig.world.a, &rig.pages);
    let mut member = rig.ready(&a.member).await?;
    let mut owner = rig.ready(&a.owner).await?;
    let mut guest = rig.ready(&a.guest).await?;
    let changed = |pages: &[zettel_api::PageId]| {
        let mut page_ids = pages.to_vec();
        page_ids.sort();
        Heard::Event(WorkspaceEvent::PagesChanged { page_ids })
    };
    let forever = |shows: &str| json!({ "name": null, "shows": shows, "ends_at": null });

    // Only the member can open this one. Whoever hears nothing of it hears the next thing first.
    let link = format!("/pages/{}/public-links", pages.restricted.0);
    for (method, body) in [
        (Method::POST, forever("page_and_below")),
        (Method::DELETE, Value::Null),
    ] {
        rig.send_in(&a.member, method, &link, body).await?;
        assert_eq!(member.next().await?, changed(&[pages.restricted]));
        let name = json!({ "name": "Another name" });
        rig.send_in(&a.owner, Method::PATCH, "", name).await?;
        for client in [&mut member, &mut owner, &mut guest] {
            let expected = Heard::Event(WorkspaceEvent::WorkspaceChanged);
            assert_eq!(client.next().await?, expected);
        }
    }

    // With the pages below it: each of them to whoever can open that one.
    let links = format!("/pages/{}/public-links", pages.root.0);
    let shown = [pages.root, pages.child, pages.extended];
    let made = forever("page_and_below");
    rig.send_in(&a.owner, Method::POST, &links, made).await?;
    let made = "SELECT id::text FROM public_links WHERE page_id = $1::uuid";
    let root = pages.root.0.to_string();
    let made = rig.server.db.texts(made, &[&root]).await?;
    let made = made.into_iter().next().flatten().context("no link")?;
    for client in [&mut member, &mut owner] {
        assert_eq!(client.next().await?, changed(&shown));
    }
    // A second link that shows less is told for what it shows, although the first shows that already: nobody
    // asks what the other links of a page show, because one of them may be ending at that moment.
    let link = format!("{links}/{made}");
    for (method, at, body, heard) in [
        (Method::POST, &links, forever("page"), &shown[..1]),
        (Method::PUT, &link, forever("page"), &shown[..]),
        (Method::DELETE, &links, Value::Null, &shown[..1]),
    ] {
        rig.send_in(&a.owner, method, at, body).await?;
        for client in [&mut member, &mut owner] {
            assert_eq!(client.next().await?, changed(heard));
        }
    }
    // The guest can open one of them, and was told of that one twice.
    for _ in 0..2 {
        assert_eq!(guest.next().await?, changed(&[pages.extended]));
    }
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
    let again = until("there is a place again", async || {
        Ok(rig.open(&headers).await?.is_ok())
    });
    again.await?;
    rig.server.stop().await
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
