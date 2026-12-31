//! Previews of links and files by their address on a real server, from a site on this machine: in the way of whoever runs both at home.

use std::pin::pin;

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    ApiErrorCode, ChangeKey, CreatedPage, FileKind, FileList, LinkPreview, LinkPreviewList,
    LinkPreviewState, MarkdownBody, MarkdownWrite, PageId, PreviewTitle, UploadedFile,
    WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{Member, Settings, Site, Stage, refused, rounds, until};
use zettel_test_support::TestDb;

use crate::imports::gate;

/// Writes a link into the text of a page and asks for its preview, as somebody does who pastes one. A preview is
/// there for as long as its link is, however long a slow machine takes.
async fn paste(who: &Member, page: PageId, href: &str) -> Result<LinkPreview> {
    let markdown = format!("[a link]({href})");
    let write = who.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::from(MarkdownWrite::append(markdown)));
    write.get::<WrittenMarkdown>().await?;
    ask(who, page, href).await
}

async fn ask(who: &Member, page: PageId, href: &str) -> Result<LinkPreview> {
    let call = who.call("fetch_preview", &[&page]);
    Ok(call.body(&json!({ "href": href })).get().await?)
}

async fn seen(who: &Member, page: PageId) -> Result<Vec<LinkPreview>> {
    let list = who.call("list_previews", &[&page]);
    Ok(list.get::<LinkPreviewList>().await?.items)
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
        .set("ZETTEL_LINK_PREVIEWS_ALLOW", site.address().to_string())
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
    assert_eq!(title, Some(Site::TITLE));
    let picture = shown.picture.context("no picture")?;
    let bytes = guest
        .call("download_file", &[&page, &picture])
        .bytes()
        .await?;
    assert_eq!(bytes, Site::PICTURE);
    assert_eq!(site.asked(), 2);

    // Everybody who runs the server can read its log, and nobody finds there what people link to.
    stage.server.says("fetched the preview of a link").await?;
    let log = stage.server.log();
    for secret in ["a-secret-page", &site.address().to_string(), Site::TITLE] {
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
    let port = site.address().port();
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

/// The other way to the same machine: whole, as a file on the page. Everybody who may write there has it from then on.
#[tokio::test]
async fn a_file_on_a_machine_at_home_goes_on_a_page_by_its_address() -> Result<()> {
    let site = Site::start().await?;
    let mut stage = at_home(&site).await?;
    let member = stage.member(&stage.world.a.member)?;
    let page = stage.pages.child;
    let key = ChangeKey::generate();
    let fetch = async |member: &Member| {
        let body = json!({ "url": site.link("picture"), "name": "door.png", "show": true });
        let call = member.call("fetch_file", &[&page]).body(&body);
        call.key(key).get::<UploadedFile>().await
    };
    let file = fetch(&member).await?;
    assert_eq!(file.kind, FileKind::Image);
    let bytes = member.call("download_file", &[&page, &file.id]).bytes();
    assert_eq!(bytes.await?, Site::PICTURE);
    let log = stage.server.log();
    assert!(!log.contains(&site.address().to_string()), "{log}");

    // It is on the page after a crash as well, once, and the same request is known.
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let member = stage.member(&stage.world.a.member)?;
    let again = refused(fetch(&member).await)?;
    assert_eq!(again, ApiErrorCode::AlreadyDone);
    let read = member.call("read_page", &[&page]);
    let text = read.get::<MarkdownBody>().await?.markdown;
    assert_eq!(text.matches(&file.markdown).count(), 1, "{text}");
    assert_eq!(site.asked(), 1);
    let verified = stage.server.settings().run(&["verify"]).await?;
    assert_eq!(verified.code, 0, "{verified:?}");
    stage.end().await
}

/// A page with its text and its files is one request and one commit, so all of it is there after a crash, and the same request
/// makes nothing again. A text for a page that is there brings its files too.
#[tokio::test]
async fn a_page_that_was_made_with_its_files_has_them_after_a_crash() -> Result<()> {
    let site = Site::start().await?;
    let mut stage = at_home(&site).await?;
    let member = stage.member(&stage.world.a.member)?;
    let files = json!([
        { "url": site.link("picture"), "name": "door.png" },
        { "content": "aGVsbG8h", "name": "hello.txt" },
    ]);
    let title = "Our door";
    let new = json!({
        "parent_page_id": stage.pages.root, "title": title, "markdown": "It is green: [so](file:1)", "files": files,
    });
    let key = ChangeKey::generate();
    let make = async |member: &Member| {
        let call = member.call("create_page", &[]).body(&new).key(key);
        call.get::<CreatedPage>().await
    };
    let page = make(&member).await?.id;
    let write = member.call("write_page", &[&page]);
    let write = write.body(&json!({ "mode": "append", "files": files }));
    let written = write.get::<WrittenMarkdown>().await?;
    assert_eq!(written.files.len(), 2);

    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let member = stage.member(&stage.world.a.member)?;
    let again = refused(make(&member).await)?;
    assert_eq!(again, ApiErrorCode::AlreadyDone);
    let text = member.call("read_page", &[&page]);
    let text = text.get::<MarkdownBody>().await?.markdown;
    let list = member.call("list_files", &[&page]);
    let list = list.get::<FileList>().await?.items;
    assert_eq!(list.len(), 4);
    for file in list {
        let address = format!("(zettel:file/{})", file.id.0);
        assert_eq!(text.matches(&address).count(), 1, "{text}");
        let bytes = member.call("download_file", &[&page, &file.id]).bytes();
        let sent: &[u8] = match file.kind {
            FileKind::Image => Site::PICTURE,
            FileKind::Document | FileKind::Audio | FileKind::Video => b"hello!",
        };
        assert_eq!(bytes.await?, sent);
    }
    let made = "SELECT id::text FROM pages WHERE title = $1";
    assert_eq!(stage.db.texts(made, &[title]).await?.len(), 1);
    let verified = stage.server.settings().run(&["verify"]).await?;
    assert_eq!(verified.code, 0, "{verified:?}");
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
        gate::install_everywhere(&stage).await?;
        for round in rounds {
            let page = stage.pages.root;
            let member = stage.member(&stage.world.a.member)?;
            // New ones, and those of the last round once more, whose pictures are replaced.
            let links =
                [round, round.saturating_sub(1)].map(|it| site.link(&format!("round-{it}")));
            for link in &links {
                paste(&member, page, link).await?;
            }
            // Another statement each time, of those that the server makes from here on. After the last one of the
            // previews it is killed while it does nothing.
            gate::close(&stage, "%", round * 2 % 13).await?;
            let over = pin!(until_done(&member, page));
            if let Some(over) = gate::kill_there_or_after(&mut stage, over).await? {
                over?;
            }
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
