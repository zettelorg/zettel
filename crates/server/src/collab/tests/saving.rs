//! When pages are saved, which of them together, and what a page in trouble does to the others.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::Result;
use tokio::time::Instant;
use zettel_api::{PageServerMessage, StorageState};
use zettel_collab::CloseReason;
use zettel_test_support::passes;

use super::rig::{Rig, ms, stored};
use super::store::Fate;

#[tokio::test]
async fn one_edit_is_saved_at_once_and_nothing_after_it() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let before = Instant::now();
    ana.write("Hello").await?;
    ana.saved().await?;
    assert_eq!(before.elapsed(), Duration::ZERO, "something waited");
    ana.listen(Duration::from_secs(5)).await?;
    assert_eq!(rig.store.calls().len(), 1);
    assert_eq!(stored(&rig, 0), 1);
    Ok(())
}

/// While one is on its way, the next one waits 20 ms for others to come along.
#[tokio::test]
async fn two_saves_start_20_ms_apart_and_take_everything_with_them() -> Result<()> {
    let rig = Rig::new(3).await?;
    let mut tabs = Vec::new();
    for page in 0..3 {
        tabs.push(rig.open(page, 1).await?);
    }
    rig.store.decide(|_| Fate::Slow(ms(30)));
    tabs[0].write("first").await?;
    tabs[0].listen(ms(1)).await?;
    for tab in &mut tabs[1..] {
        tab.write("second").await?;
    }
    for tab in &mut tabs {
        tab.saved().await?;
    }
    let calls = rig.store.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    // The clock of a test counts whole milliseconds.
    let gap = calls[1].at - calls[0].at;
    assert!((ms(20)..=ms(21)).contains(&gap), "{gap:?}");
    assert_eq!((calls[1].pages.len(), calls[1].rows), (2, 2));
    Ok(())
}

#[tokio::test]
async fn with_no_save_on_its_way_an_edit_waits_for_nothing() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let before = Instant::now();
    for _ in 0..50 {
        ana.write("one after the other").await?;
        ana.saved().await?;
    }
    assert!(before.elapsed() < ms(20), "{:?}", before.elapsed());
    assert_eq!(rig.store.calls().len(), 50);
    Ok(())
}

#[tokio::test]
async fn nobody_hears_of_an_edit_before_it_is_saved() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(0, 2).await?;
    rig.store.decide(|_| Fate::Slow(ms(500)));
    ana.write("Hello").await?;
    ben.listen(ms(499)).await?;
    ana.listen(ms(0)).await?;
    assert_eq!((ben.browser.entries, ana.browser.unsettled()), (0, 1));
    ben.until(|ben| ben.browser.entries == 1).await?;
    ana.saved().await?;
    assert_eq!(ben.lines(), ["Hello"]);
    Ok(())
}

#[tokio::test]
async fn a_save_that_hangs_holds_up_no_other_page() -> Result<()> {
    let rig = Rig::new(2).await?;
    let stuck = rig.bodies[0].page_id();
    rig.store.decide(move |call| {
        if call.pages.contains(&stuck) {
            Fate::Hangs
        } else {
            Fate::Stored
        }
    });
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(1, 2).await?;
    ana.write("stuck").await?;
    ana.listen(ms(30)).await?;
    for round in 0..200 {
        let before = Instant::now();
        ben.write(&round.to_string()).await?;
        ben.saved().await?;
        assert!(
            before.elapsed() <= ms(21),
            "round {round}: {:?}",
            before.elapsed()
        );
        ben.listen(ms(500)).await?;
    }
    assert_eq!(stored(&rig, 0), 0);
    Ok(())
}

#[tokio::test]
async fn when_four_saves_hang_everybody_is_told_and_nobody_loses_anything() -> Result<()> {
    let rig = Rig::new(5).await?;
    rig.store.decide(|_| Fate::Hangs);
    let mut tabs = Vec::new();
    for page in 0..5 {
        let mut tab = rig.open(page, 1).await?;
        tab.write("typed").await?;
        tab.listen(ms(25)).await?;
        tabs.push(tab);
    }
    let is_told = |state| {
        move |tab: &super::rig::Tab| {
            let said = tab.browser.said.iter().rev();
            let mut storage = said.filter_map(|message| match message {
                PageServerMessage::Storage { state } => Some(*state),
                PageServerMessage::Ready { .. }
                | PageServerMessage::Level { .. }
                | PageServerMessage::Refused { .. } => None,
            });
            storage.next() == Some(state)
        }
    };
    for tab in &mut tabs {
        let before = Instant::now();
        tab.until(is_told(StorageState::Degraded)).await?;
        assert!(before.elapsed() <= ms(2_001));
    }
    rig.store.decide(|_| Fate::Stored);
    for (page, tab) in tabs.iter_mut().enumerate() {
        tab.saved().await?;
        tab.until(is_told(StorageState::Ok)).await?;
        assert_eq!(stored(&rig, page), 1);
    }
    Ok(())
}

#[tokio::test]
async fn after_a_failure_each_page_goes_alone_so_the_bad_one_is_alone_too() -> Result<()> {
    let rig = Rig::new(20).await?;
    let bad = rig.bodies[7].page_id();
    rig.store.decide(move |call| {
        if call.pages.contains(&bad) {
            Fate::Fails
        } else {
            Fate::Stored
        }
    });
    let mut tabs = Vec::new();
    for page in 0..20 {
        tabs.push(rig.open(page, 1).await?);
    }
    let before = Instant::now();
    for tab in &mut tabs {
        tab.write("typed").await?;
    }
    for (page, tab) in tabs.iter_mut().enumerate() {
        if page != 7 {
            tab.saved().await?;
        }
    }
    assert!(before.elapsed() < ms(50), "{:?}", before.elapsed());
    // It is tried again and again, less often each time, and always by itself.
    tabs[7].listen(Duration::from_secs(60)).await?;
    let calls = rig.store.calls();
    let bad_calls: Vec<_> = calls
        .iter()
        .filter(|call| call.pages.contains(&bad))
        .collect();
    assert!(bad_calls[1..].iter().all(|call| call.pages == [bad]));
    let pauses: Vec<_> = bad_calls
        .windows(2)
        .map(|two| two[1].at - two[0].at)
        .collect();
    assert_eq!(
        pauses[0],
        Duration::ZERO,
        "nobody knew that it was this one"
    );
    assert!((ms(250)..ms(255)).contains(&pauses[1]), "{pauses:?}");
    assert!(pauses[2..].iter().all(|pause| *pause >= ms(500)));
    let last = *pauses.last().unwrap();
    assert!((ms(5_000)..ms(5_005)).contains(&last), "{pauses:?}");
    rig.store.decide(|_| Fate::Stored);
    tabs[7].saved().await?;
    Ok(())
}

#[tokio::test]
async fn an_unclear_save_goes_again_with_the_same_bytes_and_is_stored_once() -> Result<()> {
    let rig = Rig::new(2).await?;
    for (page, first) in [Fate::AnswerLost, Fate::CommitLost].into_iter().enumerate() {
        let mut ana = rig.open(page, 1).await?;
        let mut ben = rig.open(page, 2).await?;
        let before = rig.store.calls().len();
        let calls = Arc::new(AtomicUsize::new(0));
        rig.store.decide(move |_| {
            if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                first
            } else {
                Fate::Stored
            }
        });
        ana.write("once").await?;
        // Typed while nobody knows: it is not in the batch that goes again.
        ana.write("later").await?;
        ana.saved().await?;
        ben.until(|ben| ben.browser.entries == 2).await?;
        let calls = &rig.store.calls()[before..];
        assert_eq!(calls[0].bytes, calls[1].bytes, "{first:?}");
        assert_eq!(stored(&rig, page), 2, "{first:?}");
        assert_eq!(ben.lines(), ["later", "once"], "{first:?}");
        assert_eq!(ana.closed, None);
    }
    Ok(())
}

/// More often than there are connections.
#[tokio::test]
async fn a_fault_in_a_save_takes_no_connection_away() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let calls = Arc::new(AtomicUsize::new(0));
    rig.store.decide(move |_| {
        if calls.fetch_add(1, Ordering::Relaxed) < 6 {
            Fate::Panics
        } else {
            Fate::Stored
        }
    });
    ana.write("saved in the end").await?;
    ana.saved().await?;
    assert_eq!(stored(&rig, 0), 1);
    Ok(())
}

#[tokio::test]
async fn a_server_that_was_replaced_closes_every_page() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(1, 2).await?;
    rig.store.decide(|_| Fate::Fenced);
    ana.write("too late").await?;
    rig.collab.replaced().await;
    assert_eq!(ana.end().await?, CloseReason::Restarting);
    assert_eq!(ben.end().await?, CloseReason::Restarting);
    assert_eq!(ana.browser.unsettled(), 1, "it was told that this is saved");
    let refused = rig.open(0, 3).await.err().map(|error| error.to_string());
    assert_eq!(refused.as_deref(), Some("no room: Restarting"));
    Ok(())
}

#[tokio::test]
async fn large_batches_go_alone_and_leave_two_connections_for_others() -> Result<()> {
    let rig = Rig::new(7).await?;
    let large = "x".repeat(300 << 10);
    rig.store.decide(|call| {
        if call.bytes > 256 << 10 {
            Fate::Slow(Duration::from_secs(1))
        } else {
            Fate::Stored
        }
    });
    let mut tabs = Vec::new();
    for page in 0..7 {
        tabs.push(rig.open(page, 1).await?);
    }
    let mut small = tabs.pop().unwrap();
    for tab in &mut tabs {
        tab.write(&large).await?;
    }
    let before = Instant::now();
    for round in 0..20 {
        small.write(&round.to_string()).await?;
        small.saved().await?;
    }
    assert!(before.elapsed() < ms(450), "{:?}", before.elapsed());
    for tab in &mut tabs {
        tab.saved().await?;
    }
    // Three times two of them.
    let took = before.elapsed();
    assert!((ms(3_000)..ms(3_100)).contains(&took), "{took:?}");
    let calls = rig.store.calls();
    let large = calls.iter().filter(|call| call.bytes > 256 << 10);
    assert!(large.clone().count() == 6 && large.clone().all(|call| call.pages.len() == 1));
    Ok(())
}

#[tokio::test]
async fn a_locked_page_is_looked_at_less_and_less_and_holds_up_nobody() -> Result<()> {
    let rig = Rig::new(2).await?;
    let locked = rig.bodies[0].page_id();
    rig.store.page(locked, |page| page.is_locked = true);
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(1, 2).await?;
    ana.write("waits").await?;
    for round in 0..50 {
        let before = Instant::now();
        ben.write(&round.to_string()).await?;
        ben.saved().await?;
        assert!(before.elapsed() <= ms(21));
        ben.listen(ms(100)).await?;
    }
    assert_eq!(ana.browser.unsettled(), 1);
    let looks = rig.store.calls();
    let looks = looks.iter().filter(|call| call.pages.contains(&locked));
    assert!((15..40).contains(&looks.count()), "in 5 seconds");
    rig.store.page(locked, |page| page.is_locked = false);
    let before = Instant::now();
    ana.saved().await?;
    assert!(before.elapsed() <= ms(271), "{:?}", before.elapsed());
    Ok(())
}

#[tokio::test]
async fn after_an_outage_everything_is_saved_within_seconds() -> Result<()> {
    let rig = Rig::new(100).await?;
    let mut tabs = Vec::new();
    for page in 0..100 {
        tabs.push(rig.open(page, 1).await?);
    }
    rig.store.go_away(true);
    // So long that the pauses between two tries have grown to the longest. If they went on to double, the next try
    // would be most of a minute away.
    for round in 0..70 {
        for tab in &mut tabs {
            tab.write(&round.to_string()).await?;
        }
        passes(Duration::from_secs(1)).await;
    }
    // By now a page is tried every 5 s, and has been for the last ten times.
    let first = rig.bodies[0].page_id();
    let calls = rig.store.calls();
    let tries: Vec<_> = calls.iter().filter(|call| call.pages == [first]).collect();
    let pauses: Vec<_> = tries.windows(2).map(|two| two[1].at - two[0].at).collect();
    let longest = Duration::from_secs(5)..ms(5005);
    let last_ten = pauses.iter().rev().take(10);
    assert_eq!(
        last_ten.filter(|pause| longest.contains(*pause)).count(),
        10,
        "{pauses:?}"
    );
    rig.store.decide(|_| Fate::Slow(ms(100)));
    rig.store.go_away(false);
    // Each has waited alone, and its next try is no more than those 5 s away. No page is to blame, so two go at a
    // time, which takes 5 s for all of them.
    let before = Instant::now();
    for (page, tab) in tabs.iter_mut().enumerate() {
        tab.saved().await?;
        assert_eq!(tab.closed, None);
        assert_eq!(stored(&rig, page), 70);
    }
    assert!(
        before.elapsed() < Duration::from_secs(11),
        "{:?}",
        before.elapsed()
    );
    Ok(())
}

#[tokio::test]
async fn while_nothing_may_be_saved_no_save_begins() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    rig.collab.set_storage(StorageState::Degraded);
    ana.write("waits").await?;
    ana.listen(Duration::from_secs(60)).await?;
    let told = PageServerMessage::Storage {
        state: StorageState::Degraded,
    };
    assert!(ana.browser.said.contains(&told));
    assert!(rig.store.calls().is_empty());
    rig.collab.set_storage(StorageState::Ok);
    ana.saved().await
}
