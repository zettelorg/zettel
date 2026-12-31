//! A server that is killed in the middle of an import, wherever that is.

use std::pin::pin;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{ImportLeft, ImportList, ImportProblem, ImportStatus};
use zettel_e2e::{Stage, rounds, until};
use zettel_test_support::trilium::{TriliumNote, export};

use super::gate::{self, close, kill_there, next_server};
use super::{Measure, done, notes, ready, start, status, upload};
use crate::files::slow::Slow;

/// How many notes become pages in one transaction.
const BATCH: usize = 25;

/// What a server does to `imports` that looks for work and finds none. It does so between any two statements of
/// anybody else: after its last step, every few seconds, and when it starts.
const LOOK: &str = "UPDATE imports SET tries = tries WHERE FALSE";

#[tokio::test]
async fn an_upload_that_the_server_did_not_survive_can_be_done_again() -> Result<()> {
    let mut stage = Stage::new().await?;
    let member = stage.member(&stage.world.a.member)?;
    let zip = export(&notes(3))?;
    let mut half = Slow::import(&member, 3 << 20).await?;
    half.send(&vec![7; 1 << 20]).await?;
    until("a part of it is stored", async || {
        let chunks = "SELECT seq::text FROM blob_chunks WHERE seq = 2";
        Ok(!stage.db.texts(chunks, &[]).await?.is_empty())
    })
    .await?;
    let imports = member
        .call("list_imports", &[])
        .get::<ImportList>()
        .await?
        .items;
    let [import] = &imports[..] else {
        anyhow::bail!("{imports:?}");
    };
    ensure!(import.status == ImportStatus::Uploading, "{import:?}");
    stage.server.kill().await?;
    next_server(&mut stage).await?;
    let interrupted = ImportStatus::Failed {
        problem: ImportProblem::Interrupted,
        left: ImportLeft::Nothing,
    };
    until("it has failed", async || {
        Ok(status(&member, import.id).await? == interrupted)
    })
    .await?;
    until("its bytes are gone", async || {
        let left = "SELECT id::text FROM blobs UNION ALL SELECT blob_id::text FROM blob_chunks";
        Ok(stage.db.texts(left, &[]).await?.is_empty())
    })
    .await?;
    let again = upload(&member, zip).await?;
    ready(&member, again).await?;
    stage.end().await
}

#[tokio::test]
async fn an_analysis_that_is_killed_anywhere_comes_to_the_same_report() -> Result<()> {
    let mut stage = Stage::new().await?;
    let (owner, member) = (
        stage.member(&stage.world.a.owner)?,
        stage.member(&stage.world.a.member)?,
    );
    let zip = export(&notes(600))?;
    let undisturbed = upload(&owner, zip.clone()).await?;
    ready(&owner, undisturbed).await?;
    gate::install(&stage).await?;
    // Of the changes to `imports`, the first says that the archive is there, and after that each server says that it has
    // the import, once for each step. A server also looks for work when it likes, which changes nothing.
    let places = [
        ("imports UPDATE", 1),
        // 500 at a time.
        ("import_items INSERT", 0),
        ("import_items INSERT", 1),
        // They are listed, and the next server knows it.
        ("imports UPDATE", 1),
        ("imports UPDATE", 0),
        // 200 at a time are read.
        ("import_items UPDATE", 0),
        ("import_items UPDATE", 1),
        // What no page shows is found out, and then the report is there.
        ("import_items UPDATE", 1),
        ("imports UPDATE", 1),
    ];
    let mut import = None;
    for (place, passes) in places {
        close(&stage, place, passes).await?;
        match import {
            None => {
                stage.db.run(LOOK, &[]).await?;
                import = Some(upload(&member, zip.clone()).await?);
            }
            Some(_) => next_server(&mut stage).await?,
        }
        kill_there(&mut stage)
            .await
            .with_context(|| format!("{place} {passes}"))?;
    }
    next_server(&mut stage).await?;
    let import = import.context("nothing was uploaded")?;
    ready(&member, import).await?;
    let same = "SELECT count(DISTINCT report)::text || ' ' || count(*) FROM imports WHERE status = 'ready'";
    assert_eq!(stage.db.texts(same, &[]).await?, [Some("1 2".to_owned())]);
    let items = "SELECT count(*)::text FROM import_items GROUP BY import_id";
    let items = stage.db.texts(items, &[]).await?;
    assert_eq!(items, vec![Some("600".to_owned()); 2]);
    stage.end().await
}

/// Three batches, each killed at every step that it has, and once more right after it.
#[tokio::test]
async fn a_run_that_is_killed_in_every_batch_makes_the_same_pages() -> Result<()> {
    let mut stage = Stage::new().await?;
    let zip = export(&notes(3 * BATCH))?;
    let measure = Measure::new(&stage, zip.clone()).await?;
    let member = stage.member(&stage.world.a.member)?;
    let import = upload(&member, zip).await?;
    ready(&member, import).await?;
    gate::install(&stage).await?;
    close(&stage, "blobs INSERT", 0).await?;
    let root = start(&member, import, stage.pages.team.top()).await?;
    let made = async |stage: &Stage| {
        let made = "SELECT count(*)::text FROM import_items i JOIN pages p ON p.id = i.page_id
                     WHERE i.state = 'imported' AND i.import_id = $1::uuid";
        let made = stage.db.texts(made, &[&import.0.to_string()]).await?;
        anyhow::Ok(
            made.into_iter()
                .flatten()
                .collect::<String>()
                .parse::<usize>()?,
        )
    };
    for batch in 0..3 {
        kill_there(&mut stage).await?;
        for (place, passes) in [
            ("blob_chunks INSERT", 7),
            ("pages INSERT", 0),
            ("files INSERT", 0),
            ("page_doc INSERT", 0),
            ("import_items UPDATE", 0),
        ] {
            assert_eq!(made(&stage).await?, batch * BATCH, "before {place}");
            close(&stage, place, passes).await?;
            next_server(&mut stage).await?;
            let killed = kill_there(&mut stage).await;
            killed.with_context(|| format!("batch {batch}, {place}"))?;
        }
        // Lets this batch go through, and stops the next one at its first step. After the last batch that is
        // where the links are stored.
        let (place, passes) = match batch {
            0 | 1 => ("blobs INSERT", 1),
            _last => ("import_items UPDATE", 1),
        };
        close(&stage, place, passes).await?;
        next_server(&mut stage).await?;
    }
    kill_there(&mut stage)
        .await
        .context("while the links are stored")?;
    assert_eq!(made(&stage).await?, 3 * BATCH);
    // The first change says that this server has it.
    close(&stage, "imports UPDATE", 1).await?;
    next_server(&mut stage).await?;
    kill_there(&mut stage).await.context("at the end")?;
    next_server(&mut stage).await?;
    done(&member, import).await?;
    measure.compare(&stage, root).await?;
    stage.end().await
}

/// It is on two pages: either both are there, or none.
#[tokio::test]
async fn a_long_note_is_there_with_all_of_its_pages_or_not_at_all() -> Result<()> {
    let mut stage = Stage::new().await?;
    // 9 MB of text are more than one document takes.
    let words = "word ".repeat(100_000);
    let paragraphs = format!("<p>{words}</p>").repeat(18);
    let mut notes = notes(3);
    notes.push(TriliumNote::text("long00000000", "Long", &paragraphs));
    let zip = export(&notes)?;
    let measure = Measure::new(&stage, zip.clone()).await?;
    let member = stage.member(&stage.world.a.member)?;
    let import = upload(&member, zip).await?;
    ready(&member, import).await?;
    gate::install(&stage).await?;
    // The first is the page that everything goes under.
    close(&stage, "pages INSERT", 1).await?;
    let root = start(&member, import, stage.pages.team.top()).await?;
    kill_there(&mut stage).await?;
    close(&stage, "import_items UPDATE", 0).await?;
    next_server(&mut stage).await?;
    kill_there(&mut stage).await?;
    let made =
        "SELECT count(*)::text FROM pages WHERE workspace_id = $1::uuid AND title LIKE 'Long%'";
    let workspace = stage.world.a.id.0.to_string();
    let made = stage.db.texts(made, &[&workspace]).await?;
    assert_eq!(made, [Some("0".to_owned())]);
    next_server(&mut stage).await?;
    done(&member, import).await?;
    measure.compare(&stage, root).await?;
    let long = "SELECT title FROM pages WHERE workspace_id = $1::uuid AND title LIKE 'Long%' ORDER BY title";
    let long = stage.db.texts(long, &[&workspace]).await?;
    let titles = ["Long", "Long (2)"].map(|title| Some(title.to_owned()));
    assert_eq!(long, titles);
    stage.end().await
}

/// At moments that nobody has thought of.
#[tokio::test]
async fn a_run_that_is_killed_again_and_again_makes_the_same_pages() -> Result<()> {
    for rounds in rounds(3)? {
        let mut stage = Stage::new().await?;
        let zip = export(&notes(120))?;
        let measure = Measure::new(&stage, zip.clone()).await?;
        let member = stage.member(&stage.world.a.member)?;
        let import = upload(&member, zip).await?;
        ready(&member, import).await?;
        gate::install(&stage).await?;
        let root = start(&member, import, stage.pages.team.top()).await?;
        for round in rounds {
            // Another statement each time, of the ones that this server gets to. After the last one of the import the
            // server is killed while it does nothing.
            close(&stage, "%", round.wrapping_mul(7919) % 23).await?;
            let over = pin!(done(&member, import));
            if let Some(over) = gate::kill_there_or_after(&mut stage, over).await? {
                over?;
            }
            next_server(&mut stage).await?;
        }
        done(&member, import).await?;
        measure.compare(&stage, root).await?;
        stage.end().await?;
    }
    Ok(())
}

/// It does not wait for an import, which goes on with the next server.
#[tokio::test]
async fn a_server_that_is_told_to_stop_stops_in_the_middle_of_an_import() -> Result<()> {
    let mut stage = Stage::new().await?;
    let zip = export(&notes(120))?;
    let measure = Measure::new(&stage, zip.clone()).await?;
    let member = stage.member(&stage.world.a.member)?;
    let import = upload(&member, zip).await?;
    ready(&member, import).await?;
    let root = start(&member, import, stage.pages.team.top()).await?;
    // How many servers have taken the import up, if it is not over.
    let taken = "SELECT tries::text FROM imports WHERE id = $1::uuid AND status = 'importing'";
    for _ in 0..3 {
        let before = stage.db.texts(taken, &[&import.0.to_string()]).await?;
        stage.server.terminate()?;
        let ended = stage.server.ends().await?;
        ensure!(ended.success(), "{ended}");
        next_server(&mut stage).await?;
        until("the next server is at the import", async || {
            let now = stage.db.texts(taken, &[&import.0.to_string()]).await?;
            Ok(now != before || now.is_empty())
        })
        .await?;
    }
    done(&member, import).await?;
    measure.compare(&stage, root).await?;
    stage.end().await
}
