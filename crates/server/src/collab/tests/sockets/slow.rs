//! Clients that read slowly, or not at all.

use anyhow::{Context as _, Result};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

use super::{Rig, ms};
use crate::collab::memory::{Owner, Payer, Purpose};
use crate::collab::tests::store::Fate;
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
    // More than 256 frames, and he reads none of them. The server would wait an hour for him.
    for _ in 0..300 {
        ana.browser.type_line(&long)?;
        ana.send_all().await?;
        ana.saved().await?;
    }
    assert_eq!(ben.end().await?, Gone::Closed(1013));
    // He comes back with what he has, and gets the rest.
    let mut ben = PageClient::open(rig.at(page), &a.member, ben.browser).await?;
    ben.until(|ben| ben.lines().len() == 300).await?;
    rig.stop().await
}

/// He pastes far more than a page may have unsaved, and nothing is saved at the moment. That is no reason to
/// close him: his browser is read on when something is saved.
#[tokio::test]
async fn whoever_is_ahead_of_the_saves_is_slowed_down_and_not_closed() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    rig.store.decide(|_| Fate::Fails);
    let long = "x".repeat(8 << 10);
    for _ in 0..1_500 {
        ben.browser.type_line(&long)?;
    }
    let (mut sink, mut stream) = (&mut ben.stream).split();
    let sending = async {
        for frame in ben.browser.unsent() {
            sink.send(Message::Binary(frame)).await?;
        }
        anyhow::Ok(())
    };
    let hearing = async { while !matches!(stream.next().await, None | Some(Err(_))) {} };
    let relief = async {
        // So much of his waits to be saved that nothing more of him is read.
        let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
        let ahead = zettel_collab::Policy::default().share_bytes_read;
        zettel_test_support::until("he is far ahead of the saves", async || {
            Ok(rooms.pools.moving.taken(Owner::Account(a.member.id)) >= ahead)
        })
        .await?;
        rig.store.decide(|_| Fate::Stored);
        anyhow::Ok(())
    };
    let still_open = tokio::select! {
        sent = async { tokio::try_join!(sending, relief) } => sent.map(|_| true)?,
        () = hearing => false,
    };
    assert!(still_open, "he was closed");
    zettel_test_support::until("all of it is stored", async || {
        Ok(rig.stored(page, |page| page.rows.len()) >= 1_500)
    })
    .await?;
    rig.stop().await
}

/// All that one account may have waiting is on other pages already.
#[tokio::test]
async fn whoever_has_too_much_unsaved_elsewhere_is_told_to_wait() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    let mut ana = rig.open(page, &a.owner, 2).await?;
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let payer = Payer {
        workspace: a.id,
        account: Some(a.member.id),
    };
    let owners = payer.owners(Purpose::Have);
    let elsewhere = rooms.pools.moving.weigh(owners, 30 << 20);
    ben.write("one letter more").await?;
    assert_eq!(ben.end().await?, Gone::Closed(1013));
    ana.write("no problem").await?;
    ana.saved().await?;
    drop(elsewhere);
    let mut ben = PageClient::open(rig.at(page), &a.member, ben.browser).await?;
    ben.saved().await?;
    rig.stop().await
}

/// A message in one piece would stay in the memory of its socket for as long as that is open.
#[tokio::test]
async fn a_large_message_goes_in_parts() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 1).await?;
    ana.write(&"x".repeat(200_000)).await?;
    ana.saved().await?;
    let mut ben = PageClient::join(rig.at(page), &a.member, Browser::new(2)?).await?;
    let mut heads = Vec::new();
    let stream = ben.stream.get_mut();
    while heads
        .last()
        .is_none_or(|(first, _)| first & 0x80 == 0 || *first == 0x89)
    {
        heads.push(skip_frame(stream).await?);
    }
    heads.retain(|(first, _)| *first != 0x89);
    let kinds: Vec<_> = heads.iter().map(|(first, _)| *first).collect();
    // Binary, then what continues it, and the last of those says so.
    assert_eq!(kinds, [0x02, 0x00, 0x00, 0x80]);
    assert!(heads.iter().all(|(_, bytes)| *bytes <= 64 << 10));
    rig.stop().await
}

/// Reads one WebSocket frame, and returns its first byte and its length.
async fn skip_frame(stream: &mut TcpStream) -> Result<(u8, usize)> {
    let first = stream.read_u8().await?;
    let bytes = match stream.read_u8().await? {
        126 => usize::from(stream.read_u16().await?),
        127 => usize::try_from(stream.read_u64().await?)?,
        bytes => bytes.into(),
    };
    stream.read_exact(&mut vec![0; bytes]).await?;
    Ok((first, bytes))
}

/// For eight people at once. What is typed on it after that goes to all of them.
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
