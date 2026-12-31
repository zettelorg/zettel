//! Pages whose content cannot be read any more, and how they begin again.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, LastGoodBody, PageId, PageVersion, RecoveredBody};
use zettel_test_support::fixtures::{Bodies, Tree};
use zettel_test_support::page_client::Gone;
use zettel_test_support::{Browser, PageClient};

use super::support::{Stage, append, refused};
use crate::support::Answer;

const RECOVERY: &str = "/recovery";
const RECOVER: &str = "/body/recover";

async fn offered(stage: &Stage, page: PageId) -> Result<Answer> {
    let member = stage.member();
    stage
        .ask(member, Method::GET, (page, RECOVERY), Value::Null)
        .await
}

async fn recover(stage: &Stage, page: PageId, from: Value) -> Result<Answer> {
    let body = json!({ "from": from });
    let member = stage.member();
    stage.ask(member, Method::POST, (page, RECOVER), body).await
}

#[tokio::test]
async fn a_damaged_page_begins_again_with_what_was_offered() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.bodies.damaged;
    let good: LastGoodBody = offered(&stage, page).await?.json()?;
    assert_eq!(good.version.on(page), stage.bodies.last_good);
    let begun: RecoveredBody = recover(&stage, page, json!(good.version)).await?.json()?;
    let read = stage.blocks(page).await?;
    assert_eq!(read.version, begun.version);
    assert_eq!(stage.lines(page).await?, ["What was here"]);
    assert_eq!(good.blocks.len(), 1);
    // It is a page like any other.
    stage
        .write(page, append("and more"))
        .await?
        .json::<Value>()?;
    assert_eq!(stage.lines(page).await?, ["What was here", "and more"]);
    // The bytes that nobody can read are still there.
    let kept = "SELECT encode(snapshot, 'escape') || damage FROM page_doc_damaged WHERE page_id = $1::uuid";
    let kept = stage.db.texts(kept, &[&page.0.to_string()]).await?;
    assert_eq!(kept, [Some("no documentsnapshot".to_owned())]);

    let again = recover(&stage, page, json!(good.version)).await?;
    refused(&again, ApiErrorCode::Conflict, "not damaged")?;
    let again = offered(&stage, page).await?;
    refused(&again, ApiErrorCode::Conflict, "not damaged")?;
    stage.close().await
}

/// Two people look at the same offer, and one of them has decided already.
#[tokio::test]
async fn only_the_version_that_is_offered_is_taken() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.bodies.damaged;
    let other = stage.blocks(stage.pages.child).await?.version;
    // Also one that would be this very version if it were not of another page.
    let elsewhere = PageVersion::of(stage.pages.child, stage.bodies.last_good);
    for other in [other, elsewhere] {
        let answer = recover(&stage, page, json!(other)).await?;
        refused(&answer, ApiErrorCode::Conflict, "another version")?;
    }
    let read = stage.ask(stage.member(), Method::GET, (page, "/body"), Value::Null);
    refused(&read.await?, ApiErrorCode::PageDamaged, "recovered")?;
    // Without anything, for somebody who says so.
    recover(&stage, page, Value::Null)
        .await?
        .json::<RecoveredBody>()?;
    assert_eq!(stage.lines(page).await?, [""; 0]);
    stage.close().await
}

/// Nothing says so in the tables: the document engine finds out, when somebody reads the page.
#[tokio::test]
async fn damage_that_nobody_has_seen_is_found_and_recovered() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let read = stage.blocks(page).await?;
    let at = page.0.to_string();
    for sql in [
        "UPDATE page_doc SET snapshot = 'nonsense' WHERE page_id = $1::uuid",
        // Or it would be read from there.
        "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1::uuid",
    ] {
        stage.db.run(sql, &[&at]).await?;
    }
    let good: LastGoodBody = offered(&stage, page).await?.json()?;
    assert_eq!(good.blocks, read.blocks);
    recover(&stage, page, json!(good.version))
        .await?
        .json::<RecoveredBody>()?;
    assert_eq!(stage.blocks(page).await?.blocks, read.blocks);
    stage.close().await
}

/// Somebody decides to begin without text while others still look at what could be read, and that is newer than
/// any version that was kept.
#[tokio::test]
async fn what_could_still_be_read_is_kept_whatever_the_page_begins_with() -> Result<()> {
    for is_empty in [true, false] {
        let stage = Stage::new().await?;
        let page = stage.bodies.damaged;
        let at = page.0.to_string();
        let none = "DELETE FROM page_revision WHERE page_id = $1::uuid";
        stage.db.run(none, &[&at]).await?;
        let good: LastGoodBody = offered(&stage, page).await?.json()?;
        let from = if is_empty {
            Value::Null
        } else {
            json!(good.version)
        };
        recover(&stage, page, from).await?.json::<RecoveredBody>()?;
        assert_eq!(stage.lines(page).await?.is_empty(), is_empty);
        assert_eq!(stage.kept(page, good.version).await?, Some(good.blocks));
        stage.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_page_of_which_nothing_is_left_can_begin_empty() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.bodies.damaged;
    let at = page.0.to_string();
    for sql in [
        "DELETE FROM page_projection WHERE page_id = $1::uuid",
        "DELETE FROM page_revision WHERE page_id = $1::uuid",
    ] {
        stage.db.run(sql, &[&at]).await?;
    }
    refused(
        &offered(&stage, page).await?,
        ApiErrorCode::NotFound,
        "nothing",
    )?;
    recover(&stage, page, Value::Null)
        .await?
        .json::<RecoveredBody>()?;
    // The same if there is something that this version does not know.
    let other = stage.pages.extended;
    let strange = "UPDATE page_projection SET blocks = '[{\"no\": 1}]' WHERE page_id = $1::uuid";
    let broken =
        "UPDATE page_doc SET snapshot = 'nonsense', damage = 'snapshot' WHERE page_id = $1::uuid";
    let kept = "UPDATE page_revision SET blocks = '1' WHERE page_id = $1::uuid";
    let log = "DELETE FROM page_doc_update WHERE page_id = $1::uuid";
    for sql in [strange, broken, kept, log] {
        stage.db.run(sql, &[&other.0.to_string()]).await?;
    }
    // Whoever reads that knows what to do.
    refused(
        &offered(&stage, other).await?,
        ApiErrorCode::NotFound,
        "`null`",
    )?;
    recover(&stage, other, Value::Null)
        .await?
        .json::<RecoveredBody>()?;
    assert_eq!(stage.lines(other).await?, [""; 0]);
    stage.write(page, append("New")).await?.json::<Value>()?;
    assert_eq!(stage.lines(page).await?, ["New"]);
    stage.close().await
}

/// Whoever had the page open before it was damaged comes back with what they have. They get the new document,
/// and do not mix the two.
#[tokio::test]
async fn whoever_comes_back_gets_the_new_document() -> Result<()> {
    let stage = Stage::new().await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let page = tree.page(stage.pages.team.top(), "Fragile").await?;
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    bodies
        .write(page, &[zettel_test_support::fixtures::paragraph("Before")])
        .await?;
    let at = page.0.to_string();
    let mut mia = stage.open(page, stage.member(), 7001).await?;
    assert_eq!(mia.browser.lines()?, ["Before"]);
    let broken =
        "UPDATE page_doc SET snapshot = 'nonsense', damage = 'snapshot' WHERE page_id = $1::uuid";
    stage.db.run(broken, &[&at]).await?;
    mia.write("Too late").await?;
    // Nothing can be saved there any more, and she is told why.
    assert_eq!(mia.end().await?, Gone::Closed(4410));
    let good: LastGoodBody = offered(&stage, page).await?.json()?;
    recover(&stage, page, json!(good.version))
        .await?
        .json::<RecoveredBody>()?;

    let came = PageClient::join(stage.at(page), stage.member(), mia.browser).await?;
    let mut came = came;
    assert_eq!(came.end().await?, Gone::Closed(4412));
    let mut fresh = PageClient::open(stage.at(page), stage.member(), Browser::new(7002)?).await?;
    assert_eq!(fresh.browser.lines()?, ["Before"]);
    fresh.write("After").await?;
    fresh.saved().await?;
    assert_eq!(stage.lines(page).await?, ["After", "Before"]);
    let last = fresh.browser.point.context("no version")?;
    assert_eq!(stage.blocks(page).await?.version.on(page), last);
    stage.close().await
}

#[tokio::test]
async fn it_takes_the_right_to_edit_a_page_that_is_not_in_the_trash() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.bodies.damaged;
    let guest = &stage.world.a.guest;
    let body = json!({ "from": PageVersion::of(page, stage.bodies.last_good) });
    // They see what is left, and may not decide.
    let read = stage.ask(guest, Method::GET, (page, RECOVERY), Value::Null);
    read.await?.json::<LastGoodBody>()?;
    let answer = stage.ask(guest, Method::POST, (page, RECOVER), body.clone());
    assert_eq!(answer.await?.refused_as()?, (403, ApiErrorCode::Forbidden));
    let trash = stage.ask(stage.member(), Method::POST, (page, "/trash"), Value::Null);
    trash.await?;
    let answer = stage.ask(stage.member(), Method::POST, (page, RECOVER), body);
    assert_eq!(
        answer.await?.refused_as()?,
        (409, ApiErrorCode::PageTrashed)
    );
    stage.close().await
}

/// It breaks while somebody types, so the tables say nothing of it yet, and the last words are only in the log.
#[tokio::test]
async fn what_was_typed_until_a_page_broke_is_offered_and_kept() -> Result<()> {
    for is_asked_for in [true, false] {
        let stage = Stage::new().await?;
        let page = stage.pages.restricted;
        let mut ana = stage.open(page, stage.member(), 7001).await?;
        let typed = ["One", "Two", "Three", "Four"];
        for line in typed {
            ana.write(line).await?;
        }
        ana.saved().await?;
        // Nothing was made of it, as in the seconds after somebody has typed.
        for sql in [
            "UPDATE page_doc SET snapshot = 'nonsense' WHERE page_id = $1::uuid",
            "DELETE FROM page_projection WHERE page_id = $1::uuid",
            "DELETE FROM page_revision WHERE page_id = $1::uuid",
        ] {
            stage.db.run(sql, &[&page.0.to_string()]).await?;
        }
        if is_asked_for {
            let good: LastGoodBody = offered(&stage, page).await?.json()?;
            assert_eq!(good.blocks.len(), typed.len());
            // Nothing more is saved there, so what was offered stays the last version.
            ana.write("Too late").await?;
            assert_eq!(ana.end().await?, Gone::Closed(4410));
        }
        recover(&stage, page, Value::Null)
            .await?
            .json::<RecoveredBody>()?;
        let kept = "SELECT jsonb_array_length(blocks)::text FROM page_revision
                     WHERE page_id = $1::uuid AND cause = 'before_restart'";
        let kept = stage.db.texts(kept, &[&page.0.to_string()]).await?;
        assert_eq!(kept, [Some("4".to_owned())], "asked for: {is_asked_for}");
        stage.close().await?;
    }
    Ok(())
}

/// Somebody has made a mistake at the database.
#[tokio::test]
async fn a_page_whose_document_is_gone_says_so_and_comes_back() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let read = stage.blocks(page).await?;
    let gone = "DELETE FROM page_doc WHERE page_id = $1::uuid";
    stage.db.run(gone, &[&page.0.to_string()]).await?;
    for rest in ["/body", "/markdown"] {
        let read = stage.ask(stage.member(), Method::GET, (page, rest), Value::Null);
        refused(&read.await?, ApiErrorCode::PageDamaged, "recovered")?;
    }
    let copy = json!({ "subpages": "none" });
    let copy = stage.ask(stage.member(), Method::POST, (page, "/duplicate"), copy);
    refused(&copy.await?, ApiErrorCode::PageDamaged, "recovered")?;
    let joined = PageClient::join(stage.at(page), stage.member(), Browser::new(7001)?).await?;
    let mut joined = joined;
    assert_eq!(joined.end().await?, Gone::Closed(4410));
    let good: LastGoodBody = offered(&stage, page).await?.json()?;
    assert_eq!(good.blocks, read.blocks);
    recover(&stage, page, json!(good.version))
        .await?
        .json::<RecoveredBody>()?;
    assert_eq!(stage.blocks(page).await?.blocks, read.blocks);
    stage.close().await
}
