//! Postgres goes away in the middle of an import, or its answers do.

use std::time::Duration;

use anyhow::Result;
use zettel_e2e::{Commit, Settings, Stage, Wire, until};
use zettel_test_support::TestDb;
use zettel_test_support::trilium::export;

use super::{Measure, done, notes, ready, start, upload};

/// A server that reaches Postgres by way of the wire.
async fn stage() -> Result<(Stage, Wire)> {
    let db = TestDb::new().await?;
    let wire = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    Ok((Stage::with(db, &settings).await?, wire))
}

#[tokio::test]
async fn an_import_waits_for_postgres_and_goes_on() -> Result<()> {
    let (stage, mut wire) = stage().await?;
    let zip = export(&notes(150))?;
    let measure = Measure::new(&stage, zip.clone()).await?;
    let member = stage.member(&stage.world.a.member)?;
    let import = upload(&member, zip.clone()).await?;
    // While it is analysed, or a moment before or after that.
    wire.cut().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    wire.mend().await?;
    until("it is ready", async || {
        let ready = "SELECT id::text FROM imports WHERE status = 'ready'";
        Ok(!stage.db.texts(ready, &[]).await?.is_empty())
    })
    .await?;
    let root = start(&member, import, stage.pages.team.top()).await?;
    // After the first batch, and after the next one.
    for pages in [20, 45] {
        until("some pages are there", async || {
            let made = "SELECT id::text FROM pages WHERE title LIKE 'Note %' OFFSET $1::int";
            // Beside those of the measure.
            let before = (150 + pages).to_string();
            Ok(!stage.db.texts(made, &[&before]).await?.is_empty())
        })
        .await?;
        wire.cut().await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        wire.mend().await?;
    }
    done(&member, import).await?;
    measure.compare(&stage, root).await?;
    stage.end().await
}

/// Each time the server does not know whether a batch was stored.
#[tokio::test]
async fn a_commit_without_an_answer_makes_no_page_twice() -> Result<()> {
    let (stage, wire) = stage().await?;
    let zip = export(&notes(150))?;
    let measure = Measure::new(&stage, zip.clone()).await?;
    let member = stage.member(&stage.world.a.member)?;
    let import = upload(&member, zip).await?;
    ready(&member, import).await?;
    let root = start(&member, import, stage.pages.team.top()).await?;
    for commit in [
        Commit::Unanswered,
        Commit::Lost,
        Commit::Unanswered,
        Commit::Lost,
    ] {
        // Of a batch, which stores its pages with their titles.
        wire.set(commit.of("Note "));
        wire.has_failed().await?;
    }
    done(&member, import).await?;
    measure.compare(&stage, root).await?;
    stage.end().await
}
