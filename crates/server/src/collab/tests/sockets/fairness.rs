//! Somebody types on one page, and everything else that a server does goes on beside it.
//!
//! Nothing here looks at a clock: what is in the way stays in the way until the typing is over. If anybody had to wait
//! for it, the typing would never be over. How long a letter takes is measured by `typing/measure.rs` in `crates/e2e`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;

use anyhow::Result;
use futures_util::future::join_all;
use zettel_test_support::page_client::PageClient;

use super::{Rig, ms};
use crate::Lane;
use crate::collab::tests::store::Fate;

/// More than fit into anything that could be waiting somewhere.
const EDITS: usize = 50;

/// One edit after the other: each is saved, and seen by somebody else, before the next one.
async fn type_on(writer: &mut PageClient, reader: &mut PageClient) -> Result<()> {
    for _ in 0..EDITS {
        let before = reader.browser.entries;
        writer.browser.type_into_first("a")?;
        writer.send_all().await?;
        let has_it = |reader: &PageClient| reader.browser.entries > before;
        tokio::try_join!(writer.saved(), reader.until(has_it))?;
    }
    Ok(())
}

/// Holds the lock that every change in a workspace needs, until it is told to let go.
const HOLD_WORKSPACE: &str = "DO $$ BEGIN PERFORM 1 FROM workspaces FOR UPDATE;
    FOR waited IN 1..60000 LOOP
      EXIT WHEN EXISTS (SELECT 1 FROM instance_settings WHERE workspace_quota_bytes = 1);
      PERFORM pg_sleep(0.01);
    END LOOP; END $$";
const LET_GO: &str = "UPDATE instance_settings SET workspace_quota_bytes = 1";
const HOLDERS: &str = "SELECT l.pid::text FROM pg_locks l JOIN pg_class c ON c.oid = l.relation
      WHERE c.relname = 'workspaces' AND l.mode = 'RowShareLock' AND l.granted
        AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database())";

/// One page is locked by somebody else, the save of another one does not end, all that is made in the background waits,
/// a transaction holds the workspace, and a page of 3 MB is pasted, saved and opened.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typing_waits_for_nothing_that_goes_on_beside_it() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.member, 1).await?;
    let mut ben = rig.open(page, &a.owner, 2).await?;
    ana.write("start").await?;
    ana.saved().await?;
    ben.until(|ben| ben.browser.entries == 1).await?;

    let (locked, stuck) = (rig.pages.child, rig.pages.extended);
    let mut on_locked = rig.open(locked, &a.owner, 3).await?;
    let mut on_stuck = rig.open(stuck, &a.owner, 4).await?;
    rig.stored(locked, |page| page.is_locked = true);
    rig.store.decide(move |call| {
        if call.pages.contains(&stuck) {
            Fate::Held
        } else {
            Fate::Stored
        }
    });
    on_locked.write("waits").await?;
    on_stuck.write("is stuck").await?;
    let is_stuck = || {
        let calls = rig.store.calls();
        calls.iter().any(|call| call.pages.contains(&stuck))
    };
    while !is_stuck() {
        tokio::time::sleep(ms(5)).await;
    }

    // Every place on the processor for what is made in the background is taken.
    let cpu = rig.state.cpu().clone();
    let places = 64;
    let (finish, finished) = sync_channel::<()>(0);
    let finished = std::sync::Arc::new(std::sync::Mutex::new(finished));
    let busy = join_all((0..places).map(|_| {
        let finished = std::sync::Arc::clone(&finished);
        cpu.run(Lane::Settle, move || finished.lock().unwrap().recv())
    }));

    let mut large = rig.open(rig.pages.shared, &a.member, 5).await?;
    let is_over = AtomicBool::new(false);
    let holding = rig.test_db.run(HOLD_WORKSPACE, &[]);
    let others = async {
        // Again and again, for as long as somebody types.
        let mut client = 6;
        while client == 6 || !is_over.load(Ordering::Relaxed) {
            if client < 9 {
                large.write(&"x".repeat(1 << 20)).await?;
                large.saved().await?;
            }
            drop(rig.open(rig.pages.shared, &a.admin, client).await?);
            client += 1;
        }
        anyhow::Ok(())
    };
    let typing = async {
        while rig.test_db.texts(HOLDERS, &[]).await?.is_empty() {
            tokio::time::sleep(ms(5)).await;
        }
        type_on(&mut ana, &mut ben).await?;
        is_over.store(true, Ordering::Relaxed);
        rig.test_db.run(LET_GO, &[]).await?;
        drop(finish);
        anyhow::Ok(())
    };
    let (_, (), (), _) = tokio::try_join!(holding, others, typing, async {
        busy.await;
        anyhow::Ok(())
    })?;
    // They really were in the way all the time.
    assert_eq!(
        (on_locked.browser.unsettled(), on_stuck.browser.unsettled()),
        (1, 1)
    );
    rig.stored(locked, |page| page.is_locked = false);
    rig.store.let_go();
    on_locked.saved().await?;
    on_stuck.saved().await?;
    rig.stop().await
}
