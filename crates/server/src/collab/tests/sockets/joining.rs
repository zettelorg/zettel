//! Coming to a page, for the first time and again.

use anyhow::Result;
use axum::http::{StatusCode, header};
use futures_util::SinkExt as _;
use tokio_tungstenite::tungstenite::Message;
use zettel_api::{AccessLevel, TokenScope};
use zettel_collab::{Generation, History};
use zettel_test_support::fixtures::World;

use super::{Rig, ms};
use zettel_test_support::Browser;
use zettel_test_support::page_client::{Gone, PageClient, ROOMY, connect, connect_with};

#[tokio::test]
async fn two_people_see_what_the_other_one_types() -> Result<()> {
    let rig = Rig::new().await?;
    let page = rig.pages.root;
    let mut ana = rig.open(page, &rig.world.a.member, 1).await?;
    let mut ben = rig.open(page, &rig.world.a.owner, 2).await?;
    ana.write("Hello Ben").await?;
    ben.until(|ben| ben.browser.entries == 1).await?;
    ben.write("Hello Ana").await?;
    ana.until(|ana| ana.browser.entries == 1).await?;
    ana.saved().await?;
    ben.saved().await?;
    assert_eq!(ana.lines(), ["Hello Ana", "Hello Ben"]);
    assert_eq!(ana.lines(), ben.lines());
    rig.stop().await
}

#[tokio::test]
async fn whoever_may_not_read_the_page_gets_no_socket() -> Result<()> {
    let rig = Rig::new().await?;
    let World { a, b, outsider, .. } = &rig.world;
    for (page, actor, status) in [
        (rig.pages.root, outsider, StatusCode::NOT_FOUND),
        (rig.pages.root, &b.owner, StatusCode::NOT_FOUND),
        (rig.pages.restricted, &a.owner, StatusCode::NOT_FOUND),
        (rig.pages.diary, &a.owner, StatusCode::NOT_FOUND),
    ] {
        let refused = connect(rig.at(page), actor, ROOMY).await?.err();
        assert_eq!(refused, Some(status), "{page:?}");
    }
    let nobody = (header::COOKIE, "zettel_session=0");
    let refused = connect_with(rig.at(rig.pages.root), nobody, ROOMY).await?;
    assert_eq!(refused.err(), Some(StatusCode::UNAUTHORIZED));
    rig.stop().await
}

#[tokio::test]
async fn a_program_and_a_page_in_the_trash_can_only_read() -> Result<()> {
    let rig = Rig::new().await?;
    let a = &rig.world.a;
    let secret = a
        .api_token(&rig.test_db, &a.member, TokenScope::Read)
        .await?;
    let bearer = format!("Bearer {secret}");
    let at = rig.at(rig.pages.root);
    let opened = connect_with(at, (header::AUTHORIZATION, &bearer), ROOMY).await?;
    let mut browser = Browser::new(1)?;
    let join = browser.join()?;
    let mut program = PageClient {
        browser,
        stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    };
    program.send(join).await?;
    program.until(|program| program.level().is_some()).await?;
    assert_eq!(program.level(), Some(AccessLevel::View));

    let trashed = rig.open(rig.pages.trashed, &a.owner, 2).await?;
    assert_eq!(trashed.level(), Some(AccessLevel::View));
    let live = rig.open(rig.pages.root, &a.owner, 2).await?;
    assert_eq!(live.level(), Some(AccessLevel::Full));
    rig.stop().await
}

#[tokio::test]
async fn two_tabs_of_one_person_end_up_equal_though_one_was_away() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, member) = (rig.pages.root, &rig.world.a.member);
    let mut first = rig.open(page, member, 1).await?;
    let mut second = rig.open(page, member, 2).await?;
    first.write("in both").await?;
    second.until(|tab| tab.browser.entries == 1).await?;
    let mut away = second.browser;
    // Dropped without a word, as when a laptop is closed.
    drop(second.stream);
    first.write("while the other one is away").await?;
    first.saved().await?;
    away.type_line("typed without a connection")?;
    let mut second = PageClient::open(rig.at(page), member, away).await?;
    second.saved().await?;
    first.until(|tab| tab.browser.entries == 1).await?;
    assert_eq!(first.lines().len(), 3);
    let (mut one, mut other) = (first.lines(), second.lines());
    one.sort();
    other.sort();
    assert_eq!(one, other);
    rig.stop().await
}

/// While the page loads, the browser has nothing to say. What it said would be lost without a word.
#[tokio::test]
async fn whoever_types_before_they_are_on_the_page_is_closed() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, member) = (rig.pages.root, &rig.world.a.member);
    rig.store.hold_reads(true);
    let mut hasty = PageClient::join(rig.at(page), member, Browser::new(1)?).await?;
    hasty.write("too early").await?;
    assert_eq!(hasty.end().await?, Gone::Closed(4400));
    rig.store.hold_reads(false);
    let mut again = PageClient::open(rig.at(page), member, hasty.browser).await?;
    again.saved().await?;
    rig.stop().await
}

/// Straight from the log, while others go on typing.
#[tokio::test]
async fn whoever_was_away_for_5_000_entries_gets_each_of_them() -> Result<()> {
    let rig = Rig::new().await?;
    let page = rig.pages.root;
    let mut ana = rig.open(page, &rig.world.a.member, 1).await?;
    ana.write("start").await?;
    ana.saved().await?;
    let mut ben = rig.open(page, &rig.world.a.owner, 2).await?;
    ana.write("known to both").await?;
    ben.until(|ben| ben.browser.entries == 1).await?;
    let away = ben.browser;
    drop(ben.stream);
    for _ in 0..5_000 {
        ana.browser.type_into_first("x")?;
    }
    ana.send_all().await?;
    ana.saved().await?;
    let mut ben = PageClient::join(rig.at(page), &rig.world.a.owner, away).await?;
    let coming = ben.until(|ben| ben.browser.entries == 5_051);
    let typing = async {
        for _ in 0..50 {
            ana.browser.type_into_first("y")?;
            ana.send_all().await?;
            tokio::time::sleep(ms(5)).await;
        }
        ana.saved().await
    };
    tokio::try_join!(coming, typing)?;
    assert_eq!(ben.lines(), ana.lines());
    assert_eq!(ben.lines()[0].len(), 5_050 + "known to both".len());
    rig.stop().await
}

#[tokio::test]
async fn a_socket_that_does_not_speak_like_a_browser_is_closed() -> Result<()> {
    let rig = Rig::new().await?;
    let at = rig.at(rig.pages.root);
    let member = &rig.world.a.member;

    let mut old = Browser::new(1)?;
    old.schema_version += 1;
    let mut client = PageClient::join(at, member, old).await?;
    assert_eq!(client.end().await?, Gone::Closed(4426));

    for first in [
        Message::Text("hello".into()),
        Message::Binary(vec![0, 2, 1, 0].into()),
        Message::Binary(vec![9].into()),
    ] {
        let opened = connect(at, member, ROOMY).await?;
        let mut client = PageClient {
            browser: Browser::new(1)?,
            stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
            gone: None,
        };
        client.stream.send(first.clone()).await?;
        assert_eq!(client.end().await?, Gone::Closed(4400), "{first:?}");
    }

    // A second Join, and something larger than anything may be.
    let mut client = rig.open(rig.pages.root, member, 1).await?;
    let join = client.browser.join()?;
    client.send(join).await?;
    assert_eq!(client.end().await?, Gone::Closed(4400));
    let mut client = rig.open(rig.pages.root, member, 1).await?;
    // The server may stop reading before all of it is written.
    let _ = client.send(vec![0; 9 << 20].into()).await;
    assert!(matches!(
        client.end().await?,
        Gone::Closed(4413) | Gone::Lost
    ));
    rig.stop().await
}

#[tokio::test]
async fn a_client_id_belongs_to_one_account_and_to_its_newest_socket() -> Result<()> {
    let rig = Rig::new().await?;
    let page = rig.pages.root;
    let (member, owner) = (&rig.world.a.member, &rig.world.a.owner);
    let mut ana = rig.open(page, member, 7).await?;
    ana.write("mine").await?;
    ana.saved().await?;
    let mut thief = PageClient::join(rig.at(page), owner, Browser::new(7)?).await?;
    assert_eq!(thief.end().await?, Gone::Closed(4409));
    // Her own next socket takes the place of the one before, which may only look alive.
    let mut browser = Browser::new(7)?;
    browser.point = ana.browser.point;
    let _next = PageClient::join(rig.at(page), member, browser).await?;
    assert_eq!(ana.end().await?, Gone::Closed(4409));
    rig.stop().await
}

#[tokio::test]
async fn whoever_has_another_document_starts_fresh_and_a_backup_is_noticed() -> Result<()> {
    let rig = Rig::new().await?;
    let page = rig.pages.root;
    let member = rig.world.a.member.clone();
    let mut ana = rig.open(page, &member, 1).await?;
    ana.write("saved and then forgotten").await?;
    ana.saved().await?;
    let known = ana.browser;
    drop(ana.stream);
    // The room has to go first: it would not know what happens behind its back.
    rig.state.collab().stop().await;
    rig.stored(page, |page| page.rows.clear());
    let rig = rig.restart().await?;
    let mut ana = PageClient::join(rig.at(page), &member, known).await?;
    ana.until(|ana| ana.level().is_some()).await?;
    assert_eq!(ana.browser.history, Some(History::Restored));

    rig.state.collab().stop().await;
    rig.stored(page, |page| page.generation = Generation::new(2));
    let rig = rig.restart().await?;
    let mut ana = PageClient::join(rig.at(page), &member, ana.browser).await?;
    assert_eq!(ana.end().await?, Gone::Closed(4412));
    rig.stop().await
}
