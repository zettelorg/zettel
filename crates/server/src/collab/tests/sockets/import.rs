//! Somebody types while the pages of an import are made.
//!
//! Nothing here looks at a clock. How long a letter takes beside an import is measured by `imports/measure.rs` in
//! `crates/e2e`.

use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use axum::http::header;
use serde_json::json;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{Import, ImportStatus};
use zettel_test_support::trilium::{TriliumNote, export};

use super::Rig;
use crate::run_imports;

/// Uploads made-up notes into the workspace, starts the import when it is ready, and waits until it is done.
async fn import(rig: &Rig, notes: usize) -> Result<()> {
    let words = "<p>Some words of a note.</p>".repeat(200);
    let notes = (0..notes).map(|number| {
        let note = TriliumNote::text(
            &format!("note{number:08}"),
            &format!("Note {number}"),
            &words,
        );
        note.attach(&format!("file{number:08}"), "p.png", "image", &[7; 100_000])
    });
    let zip = export(&notes.collect::<Vec<_>>())?;
    let (server, owner) = (rig.at(rig.pages.root).server, &rig.world.a.owner);
    let imports = format!(
        "http://{server}/api/workspaces/{}/imports",
        rig.world.a.id.0
    );
    let request = |request: reqwest::RequestBuilder| async {
        let request = request.header(header::COOKIE, owner.cookie());
        let answer = request
            .header("sec-fetch-site", "same-origin")
            .send()
            .await?;
        anyhow::Ok(answer.error_for_status()?.json::<Import>().await?)
    };
    let upload = rig.http.post(format!("{imports}?name=notes.zip")).body(zip);
    let one = format!("{imports}/{}", request(upload).await?.id.0);
    zettel_test_support::until("the import is done", async || {
        match request(rig.http.get(&one)).await?.status {
            ImportStatus::Ready { .. } => {
                let parent = rig.pages.team.top();
                let start =
                    json!({ "parent": parent, "tags": [], "unlinked_attachments": "append" });
                request(rig.http.post(format!("{one}/start")).json(&start)).await?;
                Ok(false)
            }
            ImportStatus::Done { .. } => Ok(true),
            ImportStatus::Uploading | ImportStatus::Analysing | ImportStatus::Running { .. } => {
                Ok(false)
            }
            failed @ (ImportStatus::Failed { .. } | ImportStatus::Cancelled { .. }) => {
                anyhow::bail!("{failed:?}");
            }
        }
    })
    .await
}

/// What they type is saved and seen by somebody else, again and again, before the import is over.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typing_goes_on_beside_an_import() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.member, 1).await?;
    let mut ben = rig.open(page, &a.owner, 2).await?;
    ana.write("start").await?;
    ana.saved().await?;
    ben.until(|ben| ben.browser.entries == 1).await?;
    let started = zettel_db::body::start(&rig.test_db.url()).await?;
    let stop = CancellationToken::new();
    let mut work = JoinSet::new();
    work.spawn(run_imports(
        rig.state.clone(),
        started.writer,
        rig.state.cpu().clone(),
        stop.clone(),
    ));
    let typed = AtomicUsize::new(0);
    let typing = async {
        loop {
            let before = ben.browser.entries;
            ana.browser.type_into_first("a")?;
            ana.send_all().await?;
            tokio::try_join!(ana.saved(), ben.until(|ben| ben.browser.entries > before))?;
            typed.fetch_add(1, Ordering::Relaxed);
        }
    };
    tokio::select! {
        done = import(&rig, 200) => done?,
        broken = typing => {
            let broken: Result<()> = broken;
            broken?;
        }
    }
    let typed = typed.into_inner();
    assert!(typed > 10, "only {typed} letters");
    stop.cancel();
    while work.join_next().await.is_some() {}
    started.db.close().await;
    rig.stop().await
}
