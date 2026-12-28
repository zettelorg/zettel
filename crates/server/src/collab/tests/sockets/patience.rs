//! How long a socket waits for its client, with shorter times than a server has.

use std::time::Instant;

use anyhow::{Context as _, Result};
use futures_util::StreamExt as _;
use zettel_test_support::Browser;
use zettel_test_support::page_client::{Gone, PageClient, ROOMY, connect};

use super::{MEMORY, Rig, ms};
use crate::collab::Setup;
use crate::collab::socket::PagePace;
use crate::http::Pace;

async fn rig(pace: PagePace) -> Result<Rig> {
    let setup = Setup::new(MEMORY);
    Rig::with(Setup { pace, ..setup }).await
}

/// Somebody who has a connection and says nothing, or not yet. `buffer` is what they read without being asked.
async fn silent(rig: &Rig, buffer: u32) -> Result<PageClient> {
    let opened = connect(rig.at(rig.pages.root), &rig.world.a.member, buffer).await?;
    Ok(PageClient {
        browser: Browser::new(1)?,
        stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    })
}

#[tokio::test]
async fn whoever_never_says_who_they_are_is_told_to_come_again() -> Result<()> {
    let pace = PagePace {
        first_frame: ms(200),
        ..PagePace::default()
    };
    let rig = rig(pace).await?;
    let mut ben = silent(&rig, ROOMY).await?;
    let before = Instant::now();
    assert_eq!(ben.end().await?, Gone::Closed(1013));
    assert!(before.elapsed() > ms(100), "{:?}", before.elapsed());
    // Pings are no first frame either.
    let mut ben = silent(&rig, ROOMY).await?;
    while ben.gone.is_none() {
        let ping = tokio_tungstenite::tungstenite::Message::Ping(Default::default());
        let _ = futures_util::SinkExt::send(&mut ben.stream, ping).await;
        ben.listen(ms(50)).await?;
    }
    // What he still sent after that can take the reason away.
    assert!(matches!(ben.gone, Some(Gone::Closed(1013) | Gone::Lost)));
    rig.stop().await
}

/// Their machine sleeps, or the network is gone. How long that is, and that a pong is enough to stay, is tested in
/// `socket/wire_tests.rs`, where no machine is too slow for it.
#[tokio::test]
async fn whoever_answers_no_ping_is_gone() -> Result<()> {
    let open = Pace {
        ping: ms(50),
        silence: ms(300),
        ..Pace::default()
    };
    let rig = rig(PagePace {
        open,
        ..PagePace::default()
    })
    .await?;
    let mut asleep = PageClient::join(
        rig.at(rig.pages.root),
        &rig.world.a.member,
        Browser::new(2)?,
    )
    .await?;
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    zettel_test_support::until("nobody is watched any more", async || {
        Ok(rooms.watchers.count() == 0)
    })
    .await?;
    // He was asked, and nothing was said to him in the end: nobody is there to hear it.
    let mut heard = Vec::new();
    while let Some(Ok(message)) = asleep.stream.next().await {
        heard.push(message);
    }
    assert!(heard.iter().any(|message| message.is_ping()));
    assert!(!heard.iter().any(|message| message.is_close()));
    rig.stop().await
}

/// He answers every ping, and takes minutes for what he was sent.
#[tokio::test]
async fn whoever_takes_too_long_to_read_is_told_to_come_again() -> Result<()> {
    let pace = PagePace {
        stalled: ms(300),
        ..PagePace::default()
    };
    let rig = rig(pace).await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 100).await?;
    // Less than makes it a large message, for which there is more time.
    let line = "x".repeat(8 << 10);
    let mut ben = silent(&rig, 4 << 10).await?;
    let join = ben.browser.join()?;
    ben.send(join).await?;
    ben.until(|ben| ben.level().is_some()).await?;
    for _ in 0..100 {
        ana.browser.type_line(&line)?;
        ana.send_all().await?;
        ana.saved().await?;
    }
    ana.listen(ms(800)).await?;
    assert_eq!(ben.end().await?, Gone::Closed(1013));
    rig.stop().await
}
