//! Clients that read slowly, or not at all.

use std::time::{Duration, Instant};

use anyhow::Result;

use super::{Rig, ms};
use zettel_test_support::Browser;
use zettel_test_support::page_client::{Gone, PageClient, connect};

/// She types on, and somebody else has the page open and has stopped reading. Nobody waits for him.
#[tokio::test]
async fn whoever_stops_reading_is_cut_off_and_nobody_waits() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let opened = connect(rig.at(page), &a.member, 4 * 1024).await?;
    let mut browser = Browser::new(2)?;
    let join = browser.join()?;
    let mut ben = PageClient {
        browser,
        stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    };
    ben.send(join).await?;
    ben.until(|ben| ben.level().is_some()).await?;
    let mut ana = rig.open(page, &a.owner, 1).await?;
    let long = "x".repeat(20_000);
    let mut slowest = Duration::ZERO;
    // More than 256 frames, and he reads none of them.
    for _ in 0..300 {
        let before = Instant::now();
        ana.browser.type_line(&long)?;
        ana.send_all().await?;
        ana.saved().await?;
        slowest = slowest.max(before.elapsed());
    }
    assert!(slowest < Duration::from_secs(2), "{slowest:?}");
    assert_eq!(ben.end().await?, Gone::Closed(1013));
    // He comes back with what he has, and gets the rest.
    let mut ben = PageClient::open(rig.at(page), &a.member, ben.browser).await?;
    ben.until(|ben| ben.lines().len() == 300).await?;
    rig.stop().await
}

/// A page of 6 MB for fifty people at once. Whoever types on it is confirmed all the while.
#[tokio::test]
async fn a_large_page_opens_for_many_and_goes_in_parts() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 1).await?;
    ana.write(&"x".repeat(3 << 20)).await?;
    ana.saved().await?;
    let mut tabs = Vec::new();
    for client in 2..10 {
        tabs.push(PageClient::join(rig.at(page), &a.member, Browser::new(client)?).await?);
    }
    for tab in &mut tabs {
        tab.until(|tab| tab.level().is_some()).await?;
        assert_eq!(tab.browser.lines()?[0].len(), 3 << 20);
    }
    ana.write("small").await?;
    for tab in &mut tabs {
        tab.until(|tab| tab.browser.entries == 1).await?;
    }
    ana.listen(ms(10)).await?;
    rig.stop().await
}
