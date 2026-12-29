//! A preview is there for as long as its link is in the text of its page.

use zettel_api::{DuplicatedPage, TokenScope};
use zettel_db::previews::UNLINKED_MINUTES;

use super::*;
use crate::mcp::Assistant;
use crate::tenancy::send_with_token;

const NEVER_WRITTEN: &str = "http://example.org/never-written";

/// How many pictures of previews are stored.
const PICTURES: &str = "SELECT count(*)::text FROM blobs WHERE state = 'picture'";

impl Stage {
    /// Changes the Markdown of a page in the way that `body` says.
    pub(super) async fn write(&self, page: PageId, body: serde_json::Value) -> Result<()> {
        let call = self.app.call(Method::PUT, &self.address(page, "markdown"));
        let member = &self.world.a.member;
        let written = call.cookie(member).json(body.to_string()).send().await?;
        ensure!(written.status == StatusCode::OK, "{written:?}");
        Ok(())
    }

    async fn replace(&self, page: PageId, markdown: &str) -> Result<()> {
        let body = json!({ "mode": "replace", "markdown": markdown, "expected": null });
        self.write(page, body).await
    }

    /// One answer of the database, as soon as it is `expected`.
    pub(super) async fn until(
        &self,
        sql: &'static str,
        values: &[&str],
        expected: &str,
    ) -> Result<()> {
        for _ in 0..1500 {
            let found = self.db.texts(sql, values).await?;
            if found == [Some(expected.to_owned())] {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        anyhow::bail!("{sql} is never {expected}")
    }

    /// Waits until the server has read the text of a page, and found so many links to other sites in it.
    pub(super) async fn until_read(&self, page: PageId, links: usize) -> Result<()> {
        let read =
            "SELECT cardinality(web_links)::text FROM page_projection WHERE page_id = $1::uuid";
        let page = page.0.to_string();
        self.until(read, &[&page], &links.to_string()).await
    }

    /// The links whose previews a page has, for each way to read them: somebody who only reads, a program with a
    /// token, and an AI client.
    async fn links_shown(&self, page: PageId) -> Result<[Vec<String>; 3]> {
        let links = |previews: Vec<LinkPreview>| {
            let links = previews.into_iter().map(|it| it.href.as_str().to_owned());
            links.collect::<Vec<_>>()
        };
        let guest = self.seen(&self.world.a.guest, page).await?;
        let member = &self.world.a.member;
        let token = self.world.a.api_token(&self.db, member, TokenScope::Read);
        let token = token.await?;
        let address = self.address(page, "link-previews");
        let read = send_with_token(&self.app, &token, Method::GET, &address, json!(null));
        let by_token = read.await?.json::<LinkPreviewList>()?.previews;
        let assistant = Assistant::new(&self.app, token);
        let told = assistant.call("list_previews", json!({ "page_id": page }));
        let by_tool: LinkPreviewList = serde_json::from_value(told.await?.done()?)?;
        Ok([guest, by_token, by_tool.previews].map(links))
    }
}

pub(super) fn site(path: &str) -> Reply {
    match path {
        "/a.png" => Reply::ok("image/png", PNG),
        "/never-written" => Reply::html("<title>Not in the text</title>"),
        _ => page_with("/a.png"),
    }
}

#[tokio::test]
async fn a_preview_goes_with_its_link() -> Result<()> {
    let stage = Stage::with_text(site).await?;
    let page = stage.pages.extended;
    let text = format!("Read [this]({LINK}) first.");
    stage
        .write(page, json!({ "mode": "append", "markdown": text }))
        .await?;
    let found = stage.fetch(page, LINK).await?;
    let picture = found.shown.as_ref().and_then(|shown| shown.picture);
    let picture = picture.context("no picture")?;
    // Whoever pastes a link asks at once, and the server reads the text a moment later. So one that was asked for
    // just now is there, whatever the text says.
    stage.fetch(page, NEVER_WRITTEN).await?;
    stage.until_read(page, 1).await?;
    let both = vec![LINK.to_owned(), NEVER_WRITTEN.to_owned()];
    assert_eq!(
        stage.links_shown(page).await?,
        [(); 3].map(|()| both.clone())
    );

    // A copy has the previews of the links that are in its text, and shares their pictures.
    let copy = stage.address(page, "duplicate");
    let copy = stage
        .app
        .call(Method::POST, &copy)
        .cookie(&stage.world.a.owner);
    let copy = copy
        .json(json!({ "subpages": "none" }).to_string())
        .send()
        .await?;
    let copy = copy.json::<DuplicatedPage>()?.page.node.id;
    let copied = stage.seen(&stage.world.a.owner, copy).await?;
    assert_eq!(copied.len(), 1);
    assert_eq!(
        (&copied[0].href, &copied[0].shown),
        (&found.href, &found.shown)
    );
    assert_eq!(stage.db.texts(PICTURES, &[]).await?, [Some("1".to_owned())]);

    // The link goes, and its preview with it, for everybody and in every way.
    stage.replace(page, "Nothing to read here.").await?;
    stage.until_read(page, 0).await?;
    let one = vec![NEVER_WRITTEN.to_owned()];
    assert_eq!(
        stage.links_shown(page).await?,
        [(); 3].map(|()| one.clone())
    );
    let rest = format!("files/{}?disposition=inline", picture.0);
    let served = stage.app.call(Method::GET, &stage.address(page, &rest));
    let served = served.cookie(&stage.world.a.member).send().await?;
    assert_eq!(served.refused_as()?, (404, ApiErrorCode::NotFound));
    // The copy still has its link, its preview and the picture.
    let served = stage.app.call(Method::GET, &stage.address(copy, &rest));
    let served = served.cookie(&stage.world.a.owner).send().await?;
    assert_eq!((served.status, &served.body[..]), (StatusCode::OK, PNG));
    stage.replace(copy, "Nor here.").await?;
    stage.until(PICTURES, &[], "0").await?;

    // One whose link never came into the text is gone after a while, first for whoever reads and then from the
    // database.
    let later = "UPDATE link_previews SET asked_at = now() - ($1::int + 1) * interval '1 minute'";
    stage
        .db
        .run(later, &[&UNLINKED_MINUTES.to_string()])
        .await?;
    let nothing = Vec::<String>::new();
    assert_eq!(
        stage.links_shown(page).await?,
        [(); 3].map(|()| nothing.clone())
    );
    let rows = "SELECT count(*)::text FROM link_previews";
    assert_eq!(stage.db.texts(rows, &[]).await?, [Some("1".to_owned())]);
    stage.state.db().clean_up().await;
    assert_eq!(stage.db.texts(rows, &[]).await?, [Some("0".to_owned())]);
    stage.close().await
}

/// Only the previews of links that are there count for the most that a page has.
#[tokio::test]
async fn a_page_has_room_again_once_its_links_are_gone() -> Result<()> {
    let stage = Stage::with_text(site).await?;
    let page = stage.pages.extended;
    let links = (1..=500).map(|number| format!("[{number}](http://example.org/{number})"));
    let text = links.collect::<Vec<_>>().join(" ");
    stage
        .write(page, json!({ "mode": "append", "markdown": text }))
        .await?;
    stage.until_read(page, 500).await?;
    // Asked for long ago: they are there because the text has their links, and for no other reason.
    let fill = "INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state, asked_at)
                SELECT $1::uuid, uuidv7(), $2::uuid, link, sha256(link::bytea), 'failed', now() - interval '1 day'
                  FROM (SELECT 'http://example.org/' || n AS link FROM generate_series(1, 500) AS n) links";
    let (workspace, at) = (stage.world.a.id.0.to_string(), page.0.to_string());
    stage.db.run(fill, &[&workspace, &at]).await?;
    let member = &stage.world.a.member;
    let refused = stage.ask(member, page, NEVER_WRITTEN).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    // One of them once more is no other one.
    let again = stage.ask(member, page, "http://example.org/500").await?;
    assert_eq!(again.status, StatusCode::ACCEPTED);

    stage.replace(page, "No links any more.").await?;
    stage.until_read(page, 0).await?;
    let rows = "SELECT count(*)::text FROM link_previews";
    assert_eq!(stage.db.texts(rows, &[]).await?, [Some("0".to_owned())]);
    let asked = stage.ask(member, page, NEVER_WRITTEN).await?;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    stage.close().await
}
