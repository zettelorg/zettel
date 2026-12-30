//! Coming to a page, for the first time and again.

use anyhow::Result;
use axum::http::{StatusCode, header};
use futures_util::SinkExt as _;
use futures_util::future::try_join_all;
use reqwest::Method;
use serde_json::json;
use tokio_tungstenite::tungstenite::Message;
use zettel_api::{AccessLevel, TokenScope};
use zettel_collab::{Generation, History};
use zettel_test_support::fixtures::World;

use super::Rig;
use crate::collab::settle::load;
use crate::collab::tests::store::{At, Door};
use zettel_doc::engine::DocEngine as _;
use zettel_test_support::page_client::{Gone, PageClient, ROOMY, connect, connect_with};
use zettel_test_support::{Browser, socket};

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
async fn everybody_sees_whose_cursor_is_where_until_they_leave() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.member, 1).await?;
    let mut ben = rig.open(page, &a.owner, 2).await?;
    let cursor = ana.browser.move_cursor(1, "here")?;
    ana.send(cursor).await?;
    ben.until(|ben| ben.browser.others.contains_key(&1)).await?;
    let state = &ben.browser.others[&1];
    assert_eq!(state["cursor"], "here");
    assert_eq!(state["user"]["user_id"], json!(a.member.id));
    // As a laptop that is closed.
    drop(ana);
    ben.until(|ben| ben.browser.others[&1].is_null()).await?;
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
    rig.store.door(At::Reads, Door::Shut);
    let mut hasty = PageClient::join(rig.at(page), member, Browser::new(1)?).await?;
    hasty.write("too early").await?;
    assert_eq!(hasty.end().await?, Gone::Closed(4400));
    rig.store.door(At::Reads, Door::Open);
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
    // She types while the first part of the log is on its way to him, and goes on when he has it.
    rig.store.door(At::Logs, Door::Shut);
    let mut ben = PageClient::join(rig.at(page), &rig.world.a.owner, away).await?;
    zettel_test_support::until("a part of the log is on its way to him", async || {
        Ok(rig.store.there(At::Logs) == 1)
    })
    .await?;
    for letter in 0..50 {
        if letter == 25 {
            rig.store.door(At::Logs, Door::Open);
            ben.until(|ben| ben.browser.entries > 1).await?;
        }
        ana.browser.type_into_first("y")?;
        ana.send_all().await?;
        ana.saved().await?;
    }
    ben.until(|ben| ben.browser.entries == 5_051).await?;
    assert_eq!(ben.lines(), ana.lines());
    assert_eq!(ben.lines()[0].len(), 5_050 + "known to both".len());
    rig.stop().await
}

/// He was away for more than a week, and what he missed is only in the snapshot. He gets the page itself, and
/// what he typed meanwhile is on it afterwards.
#[tokio::test]
async fn whoever_comes_back_after_the_log_was_cleaned_gets_the_page() -> Result<()> {
    let rig = Rig::new().await?;
    let page = rig.pages.root;
    let (member, owner) = (rig.world.a.member.clone(), rig.world.a.owner.clone());
    let mut ben = rig.open(page, &member, 1).await?;
    ben.write("known").await?;
    ben.saved().await?;
    let mut away = ben.browser;
    drop(ben.stream);
    let mut ana = rig.open(page, &owner, 2).await?;
    ana.write("missed").await?;
    ana.saved().await?;
    drop(ana);
    let rig = rig.restart().await?;
    rig.stored(page, |page| {
        let document = load(&page.content()).unwrap();
        let snapshot = document.encode_snapshot().unwrap().into_bytes();
        (page.snapshot_at, page.snapshot) = (page.last(), Some(snapshot.into()));
        page.rows.clear();
    });
    away.type_line("typed on a train")?;
    let mut ben = PageClient::open(rig.at(page), &member, away).await?;
    ben.saved().await?;
    assert_eq!(ben.browser.history, Some(History::NotKnown));
    let mut lines = ben.lines();
    lines.sort();
    assert_eq!(lines, ["known", "missed", "typed on a train"]);
    rig.stop().await
}

/// Others type faster than he reads: when he has the log, more has come than the room still has. So all of
/// his tabs read on, and none of them waits for another one.
#[tokio::test]
async fn whoever_falls_behind_while_joining_reads_on() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 100).await?;
    ana.write("known").await?;
    ana.saved().await?;
    let mut away = Vec::new();
    for client in 1..=8 {
        let tab = rig.open(page, &a.member, client).await?;
        away.push(tab.browser);
    }
    ana.browser.type_into_first("y")?;
    ana.send_all().await?;
    ana.saved().await?;
    rig.store.door(At::Logs, Door::Shut);
    let at = rig.at(page);
    let coming = away
        .into_iter()
        .map(|browser| PageClient::open(at, &a.member, browser));
    let typing = async {
        // Two of his tabs read at a time. These have read the log, and it is on its way to them.
        zettel_test_support::until("the log is on its way to two of them", async || {
            Ok(rig.store.there(At::Logs) == 2)
        })
        .await?;
        for _ in 0..600 {
            ana.browser.type_into_first("x")?;
        }
        ana.send_all().await?;
        ana.saved().await?;
        rig.store.door(At::Logs, Door::Open);
        anyhow::Ok(())
    };
    let (tabs, ()) = tokio::try_join!(try_join_all(coming), typing)?;
    for tab in tabs {
        assert_eq!(tab.lines(), ana.lines());
    }
    rig.stop().await
}

/// She has typed into a block and left. He was away, and deletes the block without having seen that.
#[tokio::test]
async fn text_that_somebody_deletes_unseen_comes_back() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 1).await?;
    ana.write("known to both").await?;
    ana.saved().await?;
    let mut away = rig.open(page, &a.member, 2).await?.browser;
    ana.browser.type_into_first("only hers, ")?;
    ana.send_all().await?;
    ana.saved().await?;
    drop(ana);
    away.delete_first()?;
    let mut ben = PageClient::open(rig.at(page), &a.member, away).await?;
    ben.saved().await?;
    ben.until(|ben| ben.lines() == ["only hers, "]).await?;
    rig.stop().await
}

/// Entries are cleaned away while he reads them.
#[tokio::test]
async fn whoever_reads_the_log_while_it_is_cleaned_gets_the_page() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    ben.write("known").await?;
    ben.saved().await?;
    let away = ben.browser;
    drop(ben.stream);
    let mut ana = rig.open(page, &a.owner, 2).await?;
    for _ in 0..1_200 {
        ana.browser.type_into_first("x")?;
    }
    ana.send_all().await?;
    ana.saved().await?;
    // The first part of the log is there when it is looked at, and the second is not when it is read.
    rig.stored(page, |page| page.cleaned_after = Some(1_000));
    let mut ben = PageClient::open(rig.at(page), &a.member, away).await?;
    ben.until(|ben| ben.browser.history == Some(History::NotKnown))
        .await?;
    assert_eq!(ben.lines(), ana.lines());
    rig.stop().await
}

#[tokio::test]
async fn a_page_of_another_site_gets_no_socket() -> Result<()> {
    let rig = Rig::new().await?;
    let at = rig.at(rig.pages.root);
    let path = format!(
        "/api/workspaces/{}/pages/{}/socket",
        at.workspace.0, at.page.0
    );
    let cookie = rig.world.a.member.cookie();
    for origin in ["https://evil.test", "null"] {
        let headers = [(header::COOKIE, cookie.as_str()), (header::ORIGIN, origin)];
        let refused = socket::connect(at.server, &path, &headers, ROOMY).await?;
        assert_eq!(refused.err(), Some(StatusCode::FORBIDDEN), "{origin}");
    }
    rig.stop().await
}

/// An account has six places for what is under way. Eight open pages hold none of them.
#[tokio::test]
async fn open_pages_leave_an_account_its_places() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, member) = (rig.pages.root, &rig.world.a.member);
    let mut open = Vec::new();
    for client in 1..=8 {
        open.push(rig.open(page, member, client).await?);
    }
    let rest = format!("/pages/{}", page.0);
    let title = json!({ "edit": "set_title", "title": "Still here" });
    rig.send(member, Method::PATCH, &rest, title).await?;
    drop(open);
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
    // The server says no as soon as it knows the size, and goes on reading without keeping anything. So all of
    // it can be written, and the reason is there after it: a connection that is closed on what still comes is
    // reset, and the reason may be gone with it.
    client.send(vec![0; 9 << 20].into()).await?;
    assert_eq!(client.end().await?, Gone::Closed(4413));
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
