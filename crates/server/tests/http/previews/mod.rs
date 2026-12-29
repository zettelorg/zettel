//! Previews of links from the request to what a reader sees, with an internet of the test's own.

mod failing;
mod life;
mod turns;
mod visitors;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{
    ApiErrorCode, Info, LinkPreview, LinkPreviewContent, LinkPreviewList, LinkPreviewState,
    LinkPreviewUse, Offered, PageId, PreviewDescription, PreviewTitle,
};
use zettel_db::Db;
use zettel_fetch::{Allowed, Fetcher, Rules, Schemes};
use zettel_fetch_mock::{Internet, Reply};
use zettel_server::{AppState, Config, LinkPreviews, run_previews};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use crate::support::{Answer, App};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789";
const SITE: &str = "93.184.216.34";
const LINK: &str = "http://example.org/a";

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

struct Stage {
    db: TestDb,
    app: App,
    state: AppState,
    world: World,
    pages: PageWorld,
    internet: Internet,
    stop: CancellationToken,
    server: JoinSet<()>,
}

impl Stage {
    /// A server that fetches from an internet with `example.org`, which answers with `reply`.
    async fn new(reply: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Result<Self> {
        let rules = Rules::new(Schemes::HttpToo, Allowed::default(), Vec::new());
        Self::with(LinkPreviews::On(rules), reply).await
    }

    async fn with(
        link_previews: LinkPreviews,
        reply: impl Fn(&str) -> Reply + Send + Sync + 'static,
    ) -> Result<Self> {
        let db = TestDb::new().await?;
        let state = AppState::new(
            Db::from_pool(db.pool().clone()),
            Config {
                link_previews: link_previews.clone(),
                ..Config::for_tests()
            },
        );
        let app = App::with_state(state.clone());
        let rules = match link_previews {
            LinkPreviews::On(rules) => Some(rules),
            LinkPreviews::Off => None,
        };
        Self::on(db, (app, state), rules, reply).await
    }

    /// The same on a server whose pages can be written, so that it reads what links their text has.
    async fn with_text(reply: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Result<Self> {
        let db = TestDb::new().await?;
        let app = App::with_rooms(&db).await?;
        let state = app.state()?.clone();
        let rules = Rules::new(Schemes::HttpToo, Allowed::default(), Vec::new());
        Self::on(db, (app, state), Some(rules), reply).await
    }

    /// `rules`: how the server of `app` fetches, from an internet with `example.org`. `None`: it does not.
    async fn on(
        db: TestDb,
        (app, state): (App, AppState),
        rules: Option<Rules>,
        reply: impl Fn(&str) -> Reply + Send + Sync + 'static,
    ) -> Result<Self> {
        let world = World::create(&db).await?;
        let internet = Internet::new();
        internet.name("example.org", &[&[ip(SITE)]]);
        internet.site(SocketAddr::new(ip(SITE), 80), reply);
        let state = match rules {
            Some(rules) => {
                state.with_fetcher(Fetcher::with_network(rules, Arc::new(internet.clone())))
            }
            None => state,
        };
        let mut stage = Self {
            pages: PageWorld::create(&db, &world.a).await?,
            app,
            state,
            world,
            db,
            internet,
            stop: CancellationToken::new(),
            server: JoinSet::new(),
        };
        stage.start();
        Ok(stage)
    }

    fn start(&mut self) {
        self.stop = CancellationToken::new();
        let work = run_previews(self.state.clone(), self.stop.clone());
        self.server.spawn(work);
    }

    async fn stop(&mut self) {
        self.stop.cancel();
        while self.server.join_next().await.is_some() {}
    }

    fn address(&self, page: PageId, rest: &str) -> String {
        let workspace = self.world.a.id.0;
        format!("/api/workspaces/{workspace}/pages/{}/{rest}", page.0)
    }

    async fn ask(&self, who: &Actor, page: PageId, href: &str) -> Result<Answer> {
        let address = self.address(page, "link-previews");
        let call = self.app.call(Method::POST, &address).cookie(who);
        call.json(json!({ "href": href }).to_string()).send().await
    }

    async fn seen(&self, who: &Actor, page: PageId) -> Result<Vec<LinkPreview>> {
        let address = self.address(page, "link-previews");
        let answer = self.app.call(Method::GET, &address).cookie(who);
        Ok(answer.send().await?.json::<LinkPreviewList>()?.previews)
    }

    /// The preview of a link once the server is done with it.
    async fn done(&self, page: PageId, href: &str) -> Result<LinkPreview> {
        for _ in 0..1500 {
            let previews = self.seen(&self.world.a.member, page).await?;
            let found = previews.into_iter().find(|it| it.href.as_str() == href);
            let found = found.context("nobody has asked")?;
            if found.state != LinkPreviewState::Waiting {
                return Ok(found);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        anyhow::bail!("{href} waits for ever")
    }

    async fn fetch(&self, page: PageId, href: &str) -> Result<LinkPreview> {
        let asked = self.ask(&self.world.a.member, page, href).await?;
        ensure!(asked.status == StatusCode::ACCEPTED, "{asked:?}");
        self.done(page, href).await
    }

    async fn used(&self) -> Result<LinkPreviewUse> {
        let call = self.app.call(Method::GET, "/api/admin/link-previews");
        let answer = call.cookie(&self.world.instance_admin).send().await?;
        ensure!(!String::from_utf8_lossy(&answer.body).contains("example.org"));
        answer.json()
    }

    async fn close(mut self) -> Result<()> {
        self.stop().await;
        self.app.stop().await;
        self.db.close().await
    }
}

/// A page with a title and a picture at this address.
fn page_with(picture: &str) -> Reply {
    Reply::html(&format!(
        "<head><title> A\ntitle &amp; more </title>
         <meta name=description content=\"<b>Bold</b> &#x202e;words\">
         <meta property=og:site_name content='The Example'>
         <meta property=og:image content='{picture}'></head>"
    ))
}

#[tokio::test]
async fn a_link_becomes_a_preview_for_everybody_who_reads_the_page() -> Result<()> {
    let stage = Stage::new(|path| match path {
        "/a.png" => Reply::ok("text/html", PNG),
        _ => page_with("/a.png"),
    })
    .await?;
    let page = stage.pages.extended;
    let found = stage.fetch(page, LINK).await?;
    assert_eq!(found.state, LinkPreviewState::Ready);
    let shown = found.shown.clone().context("nothing to show")?;
    let picture = shown.picture.context("no picture")?;
    let LinkPreviewContent {
        title,
        description,
        host,
        ..
    } = shown;
    let title = title.as_ref().map(PreviewTitle::as_str);
    assert_eq!(title, Some("A title & more"));
    let description = description.as_ref().map(PreviewDescription::as_str);
    assert_eq!(description, Some("<b>Bold</b> words"));
    // Whose server it was is what the address says, whatever the page calls itself.
    assert_eq!(host.as_str(), "example.org");
    assert_eq!(stage.internet.requests().len(), 2);

    // A guest who reads the page sees it, and gets the picture from this server, as a picture and nothing else.
    let guest = &stage.world.a.guest;
    assert_eq!(stage.seen(guest, page).await?, [found]);
    let rest = format!("files/{}?disposition=inline", picture.0);
    let address = stage.address(page, &rest);
    let served = stage.app.call(Method::GET, &address).cookie(guest);
    let served = served.send().await?;
    assert_eq!((served.status, &served.body[..]), (StatusCode::OK, PNG));
    assert_eq!(served.headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(served.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let elsewhere = stage.address(stage.pages.root, &rest);
    let refused = stage.app.call(Method::GET, &elsewhere);
    let refused = refused.cookie(&stage.world.a.member).send().await?;
    assert_eq!(refused.refused_as()?, (404, ApiErrorCode::NotFound));

    // Nobody who only reads has the server ask for anything.
    let refused = stage.ask(guest, page, LINK).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let refused = stage.ask(guest, page, "http://example.org/other").await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    assert_eq!(stage.internet.requests().len(), 2);

    let used = stage.used().await?;
    let [line] = &used.lines[..] else {
        anyhow::bail!("{used:?}");
    };
    assert_eq!(line.user_id, stage.world.a.member.id);
    assert_eq!((line.made, line.failed, line.kib), (1, 0, 1));
    stage.close().await
}

#[tokio::test]
async fn an_admin_can_turn_it_off() -> Result<()> {
    let stage = Stage::with(LinkPreviews::Off, |_| page_with("/a.png")).await?;
    let info: Info = stage.app.get("/api/info").await?.json()?;
    assert_eq!(
        (info.link_previews, info.embeds),
        (Offered::Off, Offered::On)
    );
    let page = stage.pages.root;
    let refused = stage.ask(&stage.world.a.member, page, LINK).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));

    // What somebody has asked for before is not left waiting. Nobody is shown a preview on this server, so the
    // database says what became of it.
    let member = &stage.world.a.member;
    stage
        .db
        .run(
            "INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state, asked_by)
             VALUES ($1::uuid, uuidv7(), $2::uuid, $3, sha256('x'), 'waiting', $4::uuid)",
            &[
                &stage.world.a.id.0.to_string(),
                &page.0.to_string(),
                LINK,
                &member.id.0.to_string(),
            ],
        )
        .await?;
    let state = "SELECT state FROM link_previews WHERE page_id = $1::uuid";
    stage.until(state, &[&page.0.to_string()], "failed").await?;
    assert_eq!(stage.seen(member, page).await?, []);
    assert!(stage.internet.requests().is_empty());
    stage.close().await
}

#[tokio::test]
async fn only_an_address_of_the_web_is_taken() -> Result<()> {
    let stage = Stage::new(|_| page_with("/a.png")).await?;
    for href in [
        "mailto:ana@example.org",
        "file:///etc/passwd",
        "example.org",
        "",
    ] {
        let refused = stage
            .ask(&stage.world.a.member, stage.pages.root, href)
            .await?;
        assert_eq!(
            refused.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{href}"
        );
    }
    stage.close().await
}
