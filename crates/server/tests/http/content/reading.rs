//! What a program reads, in every state that a page can be in.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::Value;
use zettel_api::{ApiErrorCode, BodyPoint, MarkdownBody, PageBody};
use zettel_test_support::fixtures::Bodies;

use super::support::{Stage, append, refused, version_of};

#[tokio::test]
async fn a_page_is_read_from_whatever_there_is_of_it() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    // From what was made of it, from its log alone, and in its second document.
    let extended = stage.blocks(pages.extended).await?;
    assert_eq!(extended.version.on(pages.extended), stage.bodies.written_at);
    assert_eq!(extended.blocks, stage.bodies.written);
    let logged = stage.blocks(pages.child).await?;
    assert_eq!(logged.version.on(pages.child), stage.bodies.logged_at);
    assert_eq!(
        stage.lines(pages.child).await?,
        ["The first line", "The second line"]
    );
    assert_eq!(stage.lines(pages.root).await?, ["The plan"]);
    // One that nobody has ever opened is empty, and one in the trash can be read.
    for page in [pages.diary, pages.trashed] {
        assert!(stage.blocks(page).await?.blocks.is_empty());
        assert_eq!(stage.markdown(page).await?.markdown, "");
    }
    // Reading stores nothing.
    let opened = "SELECT 1::text FROM page_doc WHERE page_id = $1::uuid";
    let opened = stage
        .db
        .texts(opened, &[&pages.diary.0.to_string()])
        .await?;
    assert_eq!(opened, []);
    stage.close().await
}

/// The document of a page and what was made of it have the same version, or a program would be told that a page
/// has changed because somebody has closed it.
#[tokio::test]
async fn a_version_stays_the_same_while_nobody_edits() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let before = stage.markdown(page).await?;
    let open = stage.open(page, stage.member(), 7001).await?;
    assert_eq!(stage.markdown(page).await?, before);
    let settled = "SELECT 1::text FROM page_projection p JOIN page_doc d USING (page_id)
                    WHERE p.page_id = $1::uuid AND d.snapshot_seq = p.seq";
    until(async || {
        let rows = stage.db.texts(settled, &[&page.0.to_string()]).await?;
        Ok(!rows.is_empty())
    })
    .await?;
    drop(open);
    assert_eq!(stage.markdown(page).await?, before);
    // Of a page that was never opened as well.
    let empty = stage.markdown(stage.pages.diary).await?;
    drop(stage.open(stage.pages.diary, stage.member(), 7002).await?);
    assert_eq!(stage.markdown(stage.pages.diary).await?, empty);
    stage.close().await
}

async fn until(done: impl AsyncFn() -> Result<bool>) -> Result<()> {
    for _ in 0..400 {
        if done().await? {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    anyhow::bail!("it did not happen within 10 seconds")
}

#[tokio::test]
async fn what_somebody_typed_is_read_as_soon_as_it_is_saved() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let mut ana = stage.open(page, stage.member(), 7001).await?;
    for number in 0..5 {
        let line = format!("Typed {number}");
        ana.write(&line).await?;
        ana.saved().await?;
        assert_eq!(stage.lines(page).await?[0], line);
        let point: BodyPoint = ana.browser.point.context("it knows no version")?;
        assert_eq!(stage.blocks(page).await?.version.on(page), point);
        assert_eq!(stage.markdown(page).await?.version.body().on(page), point);
    }
    stage.close().await
}

#[tokio::test]
async fn a_page_that_cannot_be_read_says_so() -> Result<()> {
    let stage = Stage::new().await?;
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    // Known to be damaged, and one whose damage nobody has seen.
    let fresh = stage.pages.diary;
    bodies.log(fresh, &["one", "two"]).await?;
    let break_it =
        "UPDATE page_doc_update SET data = 'no update' WHERE page_id = $1::uuid AND seq = 2";
    stage.db.run(break_it, &[&fresh.0.to_string()]).await?;
    for page in [stage.bodies.damaged, fresh] {
        for rest in ["/body", "/markdown"] {
            let read = stage.ask(stage.member(), Method::GET, (page, rest), Value::Null);
            refused(&read.await?, ApiErrorCode::PageDamaged, "recovered")?;
        }
        let written = stage.write(page, append("more")).await?;
        refused(&written, ApiErrorCode::PageDamaged, "recovered")?;
    }
    stage.close().await
}

#[tokio::test]
async fn both_forms_say_which_version_they_are() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let MarkdownBody { version, .. } = stage.markdown(page).await?;
    let PageBody { version: point, .. } = stage.blocks(page).await?;
    assert_eq!(version.body(), point);
    let written = stage.write(page, append("A third line")).await?;
    assert_ne!(version_of(&written)?, serde_json::to_value(version)?);
    assert_ne!(stage.blocks(page).await?.version, point);
    stage.close().await
}

#[tokio::test]
async fn a_page_that_was_never_edited_can_be_written_by_a_program_and_a_person() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.diary;
    let mut ana = stage.open(page, stage.member(), 7001).await?;
    stage.write(page, append("From a program")).await?;
    ana.until(|ana| ana.browser.lines().is_ok_and(|it| it == ["From a program"]))
        .await?;
    ana.write("From Ana").await?;
    ana.saved().await?;
    assert_eq!(stage.lines(page).await?, ["From Ana", "From a program"]);
    stage.close().await
}
