//! A page is damaged on the disk, and the family has it back.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, Block, LastGoodBody, MarkdownBody, MarkdownWrite, RecoverBody, RecoveredBody,
    WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{Stage, refused, until};
use zettel_test_support::page_client::Gone;
use zettel_test_support::{Browser, PageClient};

use super::programs::AtAShell;
use super::{at, lines};

#[tokio::test]
async fn a_damaged_page_is_recovered_and_goes_on() -> Result<()> {
    let mut stage = Stage::new().await?;
    let (a, page) = (stage.world.a.clone(), stage.pages.child);
    let member = stage.member(&a.member)?;
    let mut mia = PageClient::open(at(&stage, page), &a.member, Browser::new(1)?).await?;
    for line in ["Eggs", "Flour"] {
        mia.write(line).await?;
    }
    mia.saved().await?;
    let id = page.0.to_string();
    let settled = "SELECT 1::text FROM page_projection WHERE page_id = $1::uuid AND search_text LIKE '%Flour%'";
    until("the text is settled", async || {
        Ok(!stage.db.texts(settled, &[&id]).await?.is_empty())
    })
    .await?;

    // The server is off, and something writes over what it had stored.
    stage.server.kill().await?;
    ensure!(mia.end().await? == Gone::Lost, "{:?}", mia.gone);
    for sql in [
        "UPDATE page_doc SET snapshot = 'something else' WHERE page_id = $1::uuid",
        "UPDATE page_doc_update SET data = 'something else' WHERE page_id = $1::uuid",
        "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1::uuid",
    ] {
        ensure!(stage.db.run(sql, &[&id]).await? > 0, "{sql}");
    }
    stage.server = stage.server.settings().clone().start().await?;
    let reads = async || {
        let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
        refused(read.await)
    };
    assert_eq!(reads().await?, ApiErrorCode::PageDamaged);
    let more = WriteMarkdown::from(MarkdownWrite::append("Milk".to_owned()));
    let write = member.call("write_page", &[&page]).body(&more);
    let write = refused(write.get::<WrittenMarkdown>().await)?;
    assert_eq!(write, ApiErrorCode::PageDamaged);
    let mia = PageClient::join(at(&stage, page), &a.member, mia.browser).await?;
    let mut mia = mia;
    assert_eq!(mia.end().await?, Gone::Closed(4410));

    // She looks at what is left, and decides.
    let left = member.call("get_page_recovery", &[&page]);
    let left: LastGoodBody = left.get().await?;
    ensure!(left.blocks.len() == 2, "{left:?}");
    let from = Some(left.version);
    let recover = member.call("recover_page", &[&page]);
    let recover = recover.body(&RecoverBody { from });
    recover.get::<RecoveredBody>().await?;

    // The tab that was open gets a new document, and a script goes on as well.
    let mut again = PageClient::join(at(&stage, page), &a.member, mia.browser).await?;
    assert_eq!(again.end().await?, Gone::Closed(4412));
    let mut fresh = PageClient::open(at(&stage, page), &a.member, Browser::new(2)?).await?;
    let script = AtAShell::new(&stage, &a.admin, page).await?;
    script.append("Milk").await?;
    fresh.write("Sugar").await?;
    fresh.saved().await?;
    let read = script.read().await?;
    assert_eq!(lines(&read.markdown), ["Sugar", "Flour", "Eggs", "Milk"]);

    // It is a sound page, also for the next server, and what nobody could read is kept.
    drop(fresh);
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
    let read = lines(&read.await?.markdown);
    assert_eq!(read, ["Sugar", "Flour", "Eggs", "Milk"]);
    let kept = "SELECT encode(snapshot, 'escape') FROM page_doc_damaged WHERE page_id = $1::uuid";
    let kept = stage.db.texts(kept, &[&id]).await?;
    let kept = kept.into_iter().flatten().next().context("not kept")?;
    assert_eq!(kept, "something else");
    stage.end().await
}

/// Whoever decides that a page begins again without text may not know what could still be read of it. The last words are
/// only in its log here, and nothing was ever made of them.
#[tokio::test]
async fn a_page_that_begins_again_empty_keeps_the_last_words_as_a_version() -> Result<()> {
    let mut stage = Stage::new().await?;
    let (a, page) = (stage.world.a.clone(), stage.pages.child);
    let mut mia = PageClient::open(at(&stage, page), &a.member, Browser::new(1)?).await?;
    mia.write("The last words").await?;
    mia.saved().await?;
    stage.server.kill().await?;
    let id = page.0.to_string();
    let broken = "UPDATE page_doc SET snapshot = 'something else' WHERE page_id = $1::uuid";
    ensure!(stage.db.run(broken, &[&id]).await? == 1);
    stage.server = stage.server.settings().clone().start().await?;

    let member = stage.member(&a.member)?;
    let left = member.call("get_page_recovery", &[&page]);
    let left: LastGoodBody = left.get().await?;
    let had = serde_json::to_string(&left.blocks)?;
    ensure!(had.contains("The last words"), "{had}");
    let recover = member.call("recover_page", &[&page]);
    let recover = recover.body(&RecoverBody { from: None });
    recover.get::<RecoveredBody>().await?;
    let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
    assert_eq!(read.await?.markdown, "");
    let versions = "SELECT blocks::text FROM page_revision WHERE page_id = $1::uuid";
    let versions = stage.db.texts(versions, &[&id]).await?;
    let is_kept = |version: &Option<String>| -> Result<bool> {
        let version = version.as_deref().context("no blocks")?;
        Ok(serde_json::from_str::<Vec<Block>>(version)? == left.blocks)
    };
    let kept: Vec<bool> = versions.iter().map(is_kept).collect::<Result<_>>()?;
    ensure!(kept.contains(&true), "{versions:?}");
    stage.end().await
}
