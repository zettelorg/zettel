//! Somebody types on one page, and everything else that a server does goes on beside it.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use zettel_test_support::page_client::PageClient;

use super::{Rig, ms};
use crate::collab::tests::store::Fate;

/// Ten edits a second. Returns how long each took to being confirmed and to being seen, the longest last.
async fn type_for(
    time: Duration,
    writer: &mut PageClient,
    reader: &mut PageClient,
) -> Result<(Vec<Duration>, Vec<Duration>)> {
    let (mut confirmed, mut seen) = (Vec::new(), Vec::new());
    let begin = Instant::now();
    while begin.elapsed() < time {
        let sent = Instant::now();
        let before = reader.browser.entries;
        writer.browser.type_into_first("a")?;
        writer.send_all().await?;
        let (is_saved, is_seen) = tokio::join!(
            async {
                writer.saved().await?;
                anyhow::Ok(sent.elapsed())
            },
            async {
                let has_it = |reader: &PageClient| reader.browser.entries > before;
                reader.until(has_it).await?;
                anyhow::Ok(sent.elapsed())
            }
        );
        confirmed.push(is_saved?);
        seen.push(is_seen?);
        tokio::time::sleep(ms(100).saturating_sub(sent.elapsed())).await;
    }
    confirmed.sort_unstable();
    seen.sort_unstable();
    Ok((confirmed, seen))
}

/// Holds the lock that every change in a workspace needs, for longer than this test takes.
const HOLD_WORKSPACE: &str = "DO $$ BEGIN PERFORM 1 FROM workspaces FOR UPDATE;
    FOR waited IN 1..1000 LOOP
      EXIT WHEN EXISTS (SELECT 1 FROM instance_settings WHERE workspace_quota_bytes = 1);
      PERFORM pg_sleep(0.01);
    END LOOP; END $$";
const LET_GO: &str = "UPDATE instance_settings SET workspace_quota_bytes = 1";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typing_is_not_delayed() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.member, 1).await?;
    let mut ben = rig.open(page, &a.owner, 2).await?;
    ana.write("start").await?;
    ana.saved().await?;
    ben.until(|ben| ben.browser.entries == 1).await?;

    // One page is locked by somebody else, and the save of another one hangs.
    let (locked, stuck) = (rig.pages.child, rig.pages.extended);
    let mut on_locked = rig.open(locked, &a.owner, 3).await?;
    let mut on_stuck = rig.open(stuck, &a.owner, 4).await?;
    rig.stored(locked, |page| page.is_locked = true);
    rig.store.decide(move |call| {
        if call.pages.contains(&stuck) {
            Fate::Hangs
        } else {
            Fate::Stored
        }
    });
    on_locked.write("waits").await?;
    on_stuck.write("is stuck").await?;
    let mut large = rig.open(rig.pages.shared, &a.member, 5).await?;

    // A thread that is kept busy shows here.
    let mut longest = Duration::ZERO;
    let blocked = async {
        loop {
            let before = Instant::now();
            tokio::time::sleep(ms(5)).await;
            longest = longest.max(before.elapsed());
        }
    };
    let holding = rig.test_db.run(HOLD_WORKSPACE, &[]);
    let others = async {
        // A page of 3 MB, which is pasted, saved, settled and opened.
        for _ in 0..3 {
            large.write(&"x".repeat(1 << 20)).await?;
            large.saved().await?;
        }
        rig.open(rig.pages.shared, &a.admin, 6).await.map(drop)
    };
    let typing = async {
        let times = type_for(Duration::from_secs(5), &mut ana, &mut ben).await?;
        rig.test_db.run(LET_GO, &[]).await?;
        anyhow::Ok(times)
    };
    let work = async { tokio::try_join!(holding, others, typing) };
    let (_, _, (confirmed, seen)) = tokio::select! {
        done = work => done?,
        never = blocked => never,
    };
    let last = *confirmed.last().context("nothing was typed")?;
    let usual = seen[seen.len() * 95 / 100];
    println!("last {last:?}, seen {usual:?}, a thread was busy for {longest:?}");
    assert!(last < Duration::from_secs(1), "{last:?}");
    assert!(usual < ms(300), "{usual:?}");
    // It is 50 ms on a machine that has nothing else to do.
    assert!(longest < ms(400), "a thread was busy for {longest:?}");
    assert_eq!(
        (on_locked.browser.unsettled(), on_stuck.browser.unsettled()),
        (1, 1)
    );
    rig.stored(locked, |page| page.is_locked = false);
    on_locked.saved().await?;
    rig.store.decide(|_| Fate::Stored);
    on_stuck.saved().await?;
    rig.stop().await
}
