//! Previews of links on a real server, to a site on this machine: in the way of whoever runs both at home.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use zettel_api::{
    LinkPreview, LinkPreviewList, LinkPreviewState, PageId, PreviewTitle, WriteMarkdown,
    WrittenMarkdown,
};
use zettel_e2e::{Member, Settings, Stage, rounds, until};
use zettel_test_support::TestDb;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789";

/// A web server on this machine. Its pages have the title `At home` and a picture.
struct Site {
    address: SocketAddr,
    asked: Arc<AtomicU32>,
    _server: JoinSet<()>,
}

impl Site {
    async fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let asked = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&asked);
        let mut server = JoinSet::new();
        server.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                // Whoever asks may be killed meanwhile.
                let _ = answer(stream).await;
            }
        });
        Ok(Self {
            address,
            asked,
            _server: server,
        })
    }

    fn link(&self, path: &str) -> String {
        format!("http://{}/{path}", self.address)
    }

    fn asked(&self) -> u32 {
        self.asked.load(Ordering::Relaxed)
    }
}

async fn answer(mut stream: TcpStream) -> Result<()> {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        if stream.read_buf(&mut request).await? == 0 {
            return Ok(());
        }
    }
    let head = b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\n\r\n";
    let page = b"<head><title>At home</title><meta property=og:image content=/picture></head>";
    let body = if request.starts_with(b"GET /picture ") {
        PNG
    } else {
        page
    };
    stream.write_all(&[head, body].concat()).await?;
    Ok(stream.shutdown().await?)
}

/// Writes a link into the text of a page and asks for its preview, as somebody does who pastes one. A preview is
/// there for as long as its link is, however long a slow machine takes.
async fn paste(who: &Member, page: PageId, href: &str) -> Result<LinkPreview> {
    let markdown = format!("[a link]({href})");
    let write = who.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::Append { markdown });
    write.get::<WrittenMarkdown>().await?;
    ask(who, page, href).await
}

async fn ask(who: &Member, page: PageId, href: &str) -> Result<LinkPreview> {
    let call = who.call("fetch_preview", &[&page]);
    Ok(call.body(&json!({ "href": href })).get().await?)
}

async fn seen(who: &Member, page: PageId) -> Result<Vec<LinkPreview>> {
    let list = who.call("list_previews", &[&page]);
    Ok(list.get::<LinkPreviewList>().await?.previews)
}

async fn until_done(who: &Member, page: PageId) -> Result<Vec<LinkPreview>> {
    until("every preview is there or has failed", async || {
        let previews = seen(who, page).await?;
        let waits = |it: &LinkPreview| it.state == LinkPreviewState::Waiting;
        Ok(!previews.iter().any(waits))
    })
    .await?;
    seen(who, page).await
}

/// A server on which links to `site` are allowed, and that writes everything into its log. This machine and a
/// port that is not one of the web: only an entry that names both opens them.
async fn at_home(site: &Site) -> Result<Stage> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?
        .set("ZETTEL_LINK_PREVIEWS_ALLOW", site.address.to_string())
        .set("RUST_LOG", "debug");
    Stage::with(db, &settings).await
}

#[tokio::test]
async fn a_link_to_a_machine_at_home_has_a_preview_once_an_admin_allows_it() -> Result<()> {
    let site = Site::start().await?;
    let stage = at_home(&site).await?;
    stage
        .server
        .says("ZETTEL_LINK_PREVIEWS_ALLOW is set")
        .await?;
    let (member, guest) = (&stage.world.a.member, &stage.world.a.guest);
    let (member, guest) = (stage.member(member)?, stage.member(guest)?);
    let page = stage.pages.extended;
    let asked = paste(&member, page, &site.link("a-secret-page")).await?;
    assert_eq!(asked.state, LinkPreviewState::Waiting);
    let done = until_done(&member, page).await?;
    assert_eq!(done, seen(&guest, page).await?);
    let shown = done[0].shown.as_ref().context("nothing to show")?;
    let title = shown.title.as_ref().map(PreviewTitle::as_str);
    assert_eq!(title, Some("At home"));
    let picture = shown.picture.context("no picture")?;
    let bytes = guest
        .call("download_file", &[&page, &picture])
        .bytes()
        .await?;
    assert_eq!(bytes, PNG);
    assert_eq!(site.asked(), 2);

    // Everybody who runs the server can read its log, and nobody finds there what people link to.
    stage.server.says("fetched the preview of a link").await?;
    let log = stage.server.log();
    for secret in ["a-secret-page", &site.address.to_string(), "At home"] {
        assert!(!log.contains(secret), "{secret}");
    }
    let verified = stage.server.settings().run(&["verify"]).await?;
    assert_eq!(verified.code, 0, "{verified:?}");
    stage.end().await
}

#[tokio::test]
async fn a_link_to_this_machine_leads_nowhere_as_a_server_is_set_up_at_first() -> Result<()> {
    let site = Site::start().await?;
    let stage = Stage::new().await?;
    let member = stage.member(&stage.world.a.member)?;
    let page = stage.pages.root;
    let port = site.address.port();
    for host in ["127.0.0.1", "localhost"] {
        ask(&member, page, &format!("http://{host}:{port}/")).await?;
    }
    for preview in until_done(&member, page).await? {
        assert_eq!(
            (preview.state, preview.shown),
            (LinkPreviewState::Failed, None)
        );
    }
    assert_eq!(site.asked(), 0);
    stage.end().await
}

/// Pictures that no preview has, and what the workspaces are charged for more or less than there is.
const LEFT_OVER: &str = "
    SELECT 'picture ' || id FROM blobs b WHERE state = 'picture'
       AND NOT EXISTS (SELECT 1 FROM link_previews p WHERE p.workspace_id = b.workspace_id AND p.picture_id = b.id)
    UNION ALL
    SELECT 'room ' || workspace_id FROM workspace_storage s WHERE charged_bytes <>
           (SELECT coalesce(sum(charged_bytes), 0) FROM blobs b WHERE b.workspace_id = s.workspace_id)";

/// `Writer` does not ask for previews: one account may have a few of them waiting, and it would soon be refused.
#[tokio::test]
async fn what_somebody_has_asked_for_comes_however_often_the_server_is_killed() -> Result<()> {
    let site = Site::start().await?;
    for rounds in rounds(6)? {
        let mut stage = at_home(&site).await?;
        for round in rounds {
            let page = stage.pages.root;
            let member = stage.member(&stage.world.a.member)?;
            // New ones, and those of the last round once more, whose pictures are replaced.
            let links =
                [round, round.saturating_sub(1)].map(|it| site.link(&format!("round-{it}")));
            for link in &links {
                paste(&member, page, link).await?;
            }
            tokio::time::sleep(Duration::from_millis(u64::from(round % 7) * 9)).await;
            stage.server.kill().await?;
            stage.server = stage.server.settings().clone().start().await?;
            let member = stage.member(&stage.world.a.member)?;
            let done = until_done(&member, page).await?;
            for link in &links {
                let found = done.iter().find(|it| it.href.as_str() == link);
                let found = found.with_context(|| format!("{link} is lost"))?;
                ensure!(
                    found.state == LinkPreviewState::Ready,
                    "round {round}: {found:?}"
                );
            }
            let left_over = stage.db.texts(LEFT_OVER, &[]).await?;
            ensure!(left_over.is_empty(), "round {round}: {left_over:?}");
        }
        stage.end().await?;
    }
    Ok(())
}
