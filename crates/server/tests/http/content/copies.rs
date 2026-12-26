//! Copies of pages over HTTP, while they are edited. What is copied and who can read it, the tests of the
//! database say.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, DuplicatedPage, LastGoodBody, PageId};
use zettel_test_support::fixtures::Bodies;

use super::support::{Stage, append, refused};
use crate::support::{Answer, App};

async fn copy(stage: &Stage, page: PageId, subpages: &str) -> Result<Answer> {
    let body = json!({ "subpages": subpages });
    let member = stage.member();
    stage
        .ask(member, Method::POST, (page, "/duplicate"), body)
        .await
}

#[tokio::test]
async fn a_copy_has_what_was_saved_and_is_a_page_of_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let mut mia = stage.open(page, stage.member(), 7001).await?;
    mia.write("Typed just now").await?;
    mia.saved().await?;
    let copied: DuplicatedPage = copy(&stage, page, "none").await?.json()?;
    let copy = copied.page.node.id;
    let expected = ["Typed just now", "The first line", "The second line"];
    assert_eq!(stage.lines(copy).await?, expected);
    // The two go their own ways from here.
    stage
        .write(copy, append("On the copy"))
        .await?
        .json::<Value>()?;
    mia.write("On the original").await?;
    mia.saved().await?;
    assert_eq!(
        stage.lines(copy).await?.last().context("empty")?,
        "On the copy"
    );
    assert_eq!(stage.lines(page).await?[0], "On the original");
    assert_eq!(stage.lines(page).await?.len(), 4);
    stage.close().await
}

#[tokio::test]
async fn a_page_that_cannot_be_read_is_not_copied_as_an_empty_one() -> Result<()> {
    let stage = Stage::new().await?;
    let refusal = copy(&stage, stage.bodies.damaged, "none").await?;
    refused(&refusal, ApiErrorCode::PageDamaged, "recovered")?;
    let refusal = copy(&stage, stage.pages.root, "all").await?;
    refused(&refusal, ApiErrorCode::PageDamaged, "recovered")?;
    // Damage that nobody has seen yet.
    let page = stage.pages.diary;
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    bodies.log(page, &["one", "two"]).await?;
    let at = page.0.to_string();
    // The server may have made a snapshot of them by now.
    let break_it = "WITH log AS (UPDATE page_doc_update SET data = 'no update' WHERE page_id = $1::uuid AND seq = 2)
                    UPDATE page_doc SET snapshot = CASE WHEN snapshot_seq > 0 THEN 'no document' ELSE snapshot END
                     WHERE page_id = $1::uuid";
    stage.db.run(break_it, &[&at]).await?;
    let refusal = copy(&stage, page, "none").await?;
    refused(&refusal, ApiErrorCode::PageDamaged, "recovered")?;
    stage.close().await
}

/// The blocks are stored as well, so whoever reads the page notices nothing. Who has to recover it must be able
/// to.
#[tokio::test]
async fn damage_that_a_copy_finds_can_be_recovered() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let read = stage.blocks(page).await?;
    let broken = "UPDATE page_doc SET snapshot = 'nonsense' WHERE page_id = $1::uuid";
    stage.db.run(broken, &[&page.0.to_string()]).await?;
    let refusal = copy(&stage, page, "none").await?;
    refused(&refusal, ApiErrorCode::PageDamaged, "recovered")?;
    let offered = stage.ask(
        stage.member(),
        Method::GET,
        (page, "/recovery"),
        Value::Null,
    );
    let good: LastGoodBody = offered.await?.json()?;
    assert_eq!(good.blocks, read.blocks);
    let from = json!({ "from": good.version });
    let begun = stage.ask(stage.member(), Method::POST, (page, "/body/recover"), from);
    begun.await?.json::<Value>()?;
    copy(&stage, page, "none").await?.json::<DuplicatedPage>()?;
    stage.close().await
}

/// One that has lost its place, for example. It must not make a copy that lacks the text.
#[tokio::test]
async fn a_server_that_may_not_write_copies_only_pages_without_text() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::new(&stage.db);
    for (page, status) in [(stage.pages.child, 503), (stage.pages.diary, 201)] {
        let call = app.call(Method::POST, &stage.uri(page, "/duplicate"));
        let call = call.cookie(stage.member());
        let answer = call.json(json!({ "subpages": "none" }).to_string());
        assert_eq!(answer.send().await?.status.as_u16(), status);
    }
    stage.close().await
}
