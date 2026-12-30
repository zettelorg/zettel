//! What one account can do with many sockets, and what the others notice of it.

use std::time::Instant;

use anyhow::{Context as _, Result};
use futures_util::future::{select_all, try_join_all};
use reqwest::Method;
use serde_json::json;
use zettel_api::WorkspaceRole;
use zettel_test_support::Browser;
use zettel_test_support::fixtures::Actor;
use zettel_test_support::page_client::{Gone, PageClient, connect};

use super::{Rig, ms, patient};
use crate::Memory;
use crate::collab::Setup;
use crate::collab::memory::{Owner, Payer, Purpose};
use crate::collab::tests::store::{At, Door};

const MIB: usize = 1 << 20;

/// Somebody with a slow line asks for a page, and reads nothing of it for now. They have typed something already, so
/// what each of them gets is made for them, and is in memory for nobody else.
async fn slow(rig: &Rig, actor: &Actor, client: u32) -> Result<PageClient> {
    let opened = connect(rig.at(rig.pages.root), actor, 4 << 10).await?;
    let mut browser = Browser::new(client)?;
    browser.type_line("not sent yet")?;
    let join = browser.join()?;
    let mut tab = PageClient {
        browser,
        stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    };
    tab.send(join).await?;
    Ok(tab)
}

/// A page with so many MiB of text.
async fn large_page(rig: &Rig, mib: usize) -> Result<PageClient> {
    let mut ana = rig.open(rig.pages.root, &rig.world.a.owner, 100).await?;
    for _ in 0..mib {
        ana.write(&"x".repeat(MIB)).await?;
        ana.saved().await?;
    }
    Ok(ana)
}

/// He has all the tabs that he may have on a large page, and they read nothing. Nobody else waits for them, neither
/// for this page nor for another one.
#[tokio::test]
async fn tabs_that_do_not_read_keep_nobody_from_a_page() -> Result<()> {
    let rig = Rig::new().await?;
    let a = &rig.world.a;
    let _ana = large_page(&rig, 3).await?;
    let coming = (1..=8).map(|client| slow(&rig, &a.member, client));
    let mut his = try_join_all(coming).await?;
    // Each of his tabs has claimed the memory for the whole page, and has it or is in line for it before anybody
    // else. They do not read it, and the server would wait an hour for them.
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let unread = his.len() * 3 * MIB;
    zettel_test_support::until("his tabs have the memory for the page", async || {
        Ok(rooms.pools.moving.taken(Owner::All) >= unread)
    })
    .await?;
    let others = (10..15).map(|client| rig.open(rig.pages.root, &a.admin, client));
    let others = try_join_all(others).await?;
    assert_eq!(others[0].lines().len(), 3);
    rig.open(rig.pages.child, &a.admin, 1).await?;
    // And when he reads, he gets it too.
    until_ready(&mut his[7]).await?;
    assert_eq!(his[7].lines().len(), 4);
    rig.stop().await
}

/// A window full of tabs comes back at once. The database has 20 connections for everybody.
#[tokio::test]
async fn an_account_reads_for_two_of_its_tabs_at_a_time() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let _open = rig.open(page, &a.owner, 100).await?;
    rig.store.door(At::Reads, Door::Shut);
    let join = async |actor: &Actor, client: u32| {
        PageClient::join(rig.at(page), actor, Browser::new(client)?).await
    };
    // A tab has a line only while it reads or waits for its turn: there is none before they come, and none when
    // they are done.
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let his = rooms.budgets.catch_ups.line(a.member.id);
    assert_eq!(his.others(), 0);
    let mut tabs = Vec::new();
    for client in 1..=8 {
        tabs.push(join(&a.member, client).await?);
    }
    // So when there are as many as tabs, nobody else comes.
    zettel_test_support::until("all of his tabs read, or wait for their turn", async || {
        Ok(his.others() == tabs.len())
    })
    .await?;
    assert_eq!(rig.store.there(At::Reads), 2);
    tabs.push(join(&a.admin, 9).await?);
    // Somebody else does not wait for them.
    zettel_test_support::until("she reads as well", async || {
        Ok(rig.store.there(At::Reads) >= 3)
    })
    .await?;
    rig.store.door(At::Reads, Door::Open);
    for tab in &mut tabs {
        until_ready(tab).await?;
    }
    zettel_test_support::until("nobody of his is in line", async || Ok(his.others() == 0)).await?;
    rig.stop().await
}

/// A server so small that what they have not read is all that there is.
#[tokio::test]
async fn whoever_reads_too_slowly_is_cut_off_when_others_need_the_memory() -> Result<()> {
    let memory = Memory::from_mib(427);
    let rig = Rig::with(Setup {
        memory,
        ..patient()
    })
    .await?;
    let a = &rig.world.a;
    let ana = large_page(&rig, 3).await?;
    let mut people = Vec::new();
    for number in 0..4 {
        let name = format!("Slow {number}");
        let person = a.person(&rig.test_db, &name, WorkspaceRole::Member);
        people.push(person.await?);
    }
    let mut tabs = Vec::new();
    for (number, person) in people.iter().enumerate() {
        for tab in 0..4 {
            let client = u32::try_from(number * 4 + tab)? + 1;
            tabs.push(slow(&rig, person, client).await?);
        }
    }
    tokio::time::sleep(ms(500)).await;
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    // The rest of them wait, or this would be 48 MiB.
    let waits = rooms.pools.moving.taken(Owner::All);
    assert!(waits > 12 * MIB && waits < 26 * MIB, "{waits}");
    // They read nothing, so there is room for these only if some of them are cut off.
    let more = (20..24).map(|client| slow(&rig, &a.member, client));
    let mut more = try_join_all(more).await?;
    let ben = rig.open(rig.pages.root, &a.admin, 30).await?;
    assert_eq!(ben.lines(), ana.lines());
    // One tab of his after the other has it.
    let reading = more.iter_mut().map(until_ready);
    try_join_all(reading).await?;
    rig.stop().await
}

/// On a slow line, all of his tabs are slow. They come one after the other, and none of them is given up for another.
#[tokio::test]
async fn nobody_loses_a_tab_to_another_one_of_their_own() -> Result<()> {
    let rig = Rig::with(Setup {
        memory: Memory::from_mib(427),
        ..patient()
    })
    .await?;
    let a = &rig.world.a;
    let _ana = large_page(&rig, 3).await?;
    let coming = (1..=8).map(|client| slow(&rig, &a.member, client));
    let mut tabs = try_join_all(coming).await?;
    // Longer than others would wait for them.
    tokio::time::sleep(ms(7_000)).await;
    let reading = tabs.iter_mut().map(until_ready);
    try_join_all(reading).await?;
    rig.stop().await
}

/// A large document is being made for somebody, which this test does not let end. Everybody else who wants one waits,
/// and whoever types there does not. If they could all ask the room for theirs, she would wait for all of them.
#[tokio::test]
async fn whoever_types_waits_for_one_document_and_not_for_all() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 100).await?;
    ana.write(&"x".repeat(MIB + 1)).await?;
    ana.saved().await?;
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let making = rooms.budgets.documents_of_page.line(page).turn().await?;
    let coming = (1..=6).map(|client| come(&rig, &a.member, client));
    let mut tabs = try_join_all(coming).await?;
    // Each has claimed the memory for its document when it waits for its turn.
    let moving = &rooms.pools.moving;
    let typing = async {
        zettel_test_support::until("each has claimed its memory", async || {
            Ok(moving.taken(Owner::All) >= 6 * MIB)
        })
        .await?;
        for number in 0..10 {
            ana.browser.type_line(&format!("in between {number}"))?;
            ana.send_all().await?;
            ana.saved().await?;
        }
        anyhow::Ok(())
    };
    let somebody_has_it = select_all(tabs.iter_mut().map(|tab| Box::pin(until_ready(tab))));
    tokio::select! {
        typed = typing => typed?,
        _ = somebody_has_it => anyhow::bail!("one more was made at the same time"),
    }
    drop(making);
    for tab in &mut tabs {
        until_ready(tab).await?;
    }
    rig.stop().await
}

async fn come(rig: &Rig, actor: &Actor, client: u32) -> Result<PageClient> {
    PageClient::join(rig.at(rig.pages.root), actor, Browser::new(client)?).await
}

/// However long that takes.
async fn until_ready(tab: &mut PageClient) -> Result<()> {
    while tab.level().is_none() {
        tab.listen(ms(20)).await?;
        anyhow::ensure!(tab.gone.is_none(), "it is gone: {:?}", tab.gone);
    }
    Ok(())
}

/// A server that has moved to a much smaller machine. It could keep the page open, and has no room to send it to
/// anybody, however long they wait.
#[tokio::test]
async fn a_page_that_can_be_sent_to_nobody_says_so_at_once() -> Result<()> {
    let rig = Rig::new().await?;
    drop(large_page(&rig, 13).await?);
    let small = Setup {
        memory: Memory::from_mib(256),
        ..patient()
    };
    let rig = rig.restart_with(small).await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = PageClient::join(rig.at(page), &a.member, Browser::new(1)?).await?;
    assert_eq!(ben.end().await?, Gone::Closed(4507));
    rig.open(rig.pages.child, &a.member, 1).await?;
    rig.stop().await
}

/// The same as long as nobody knows how much of the log was deleted again.
#[tokio::test]
async fn a_page_that_may_be_smaller_than_it_seems_is_worth_another_try() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let _ana = rig.open(page, &a.owner, 1).await?;
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let somebody = Payer {
        workspace: a.id,
        account: Some(a.member.id),
    };
    let occupied = rooms.registry.occupied(somebody);
    let room = &occupied.first().context("no room")?.who;
    room.grow(60 * MIB);
    let mut ben = PageClient::join(rig.at(page), &a.member, Browser::new(2)?).await?;
    assert_eq!(ben.end().await?, Gone::Closed(1013));
    rig.stop().await
}

/// The log is read in parts, and there is memory for a part before it is read.
#[tokio::test]
async fn a_part_of_the_log_waits_until_there_is_memory_for_it() -> Result<()> {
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
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let ledger = &rooms.pools.moving;
    let payer = |account| Payer {
        workspace: a.id,
        account: Some(account),
    };
    // Enough for what somebody types, and not for a part.
    let others = (0..)
        .step_by(100_000)
        .take_while(|bytes| ledger.has_room(payer(a.member.id), Purpose::Have, bytes + 200_000));
    let left = others.last().context("nothing is left")?;
    let owners = payer(a.admin.id).owners(Purpose::Have);
    let others = ledger.weigh(owners, left);
    let mut ben = PageClient::join(rig.at(page), &a.member, away).await?;
    ben.listen(ms(700)).await?;
    assert_eq!((ben.browser.entries, ben.gone), (0, None));
    drop(others);
    until_ready(&mut ben).await?;
    assert_eq!(ben.lines(), ana.lines());
    rig.stop().await
}

/// Everybody has one tab, and there is no place for one more. That is no reason to take it from somebody.
#[tokio::test]
async fn nobody_with_one_tab_loses_it_to_somebody_new() -> Result<()> {
    let sockets = 4;
    let setup = Setup {
        sockets,
        ..patient()
    };
    let rig = Rig::with(setup).await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut there = Vec::new();
    for (person, client) in [&a.owner, &a.admin, &a.member].into_iter().zip(1..) {
        there.push(rig.open(page, person, client).await?);
    }
    let cleo = a.person(&rig.test_db, "Cleo", WorkspaceRole::Member);
    let cleo = cleo.await?;
    let mut late = PageClient::join(rig.at(page), &cleo, Browser::new(9)?).await?;
    assert_eq!(late.end().await?, Gone::Closed(1013));
    for tab in &mut there {
        tab.write("still here").await?;
        tab.saved().await?;
    }
    rig.stop().await
}

/// The page is closed because of what the member has. Only he is told that he has too much open, and only if there is
/// something else that he could close.
#[tokio::test]
async fn only_whoever_has_more_open_is_told_to_close_something() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let rooms = rig.state.collab().rooms.clone().context("no rooms")?;
    let room = || {
        let payer = Payer {
            workspace: a.id,
            account: None,
        };
        let open = rooms.registry.occupied(payer).into_iter();
        let mut open = open.map(|page| page.who);
        open.find(|room| room.body.page_id() == page)
    };
    for (other, code) in [(None, 1013), (Some(rig.pages.child), 4429)] {
        let mut his = rig.open(page, &a.member, 1).await?;
        let mut hers = rig.open(page, &a.owner, 2).await?;
        let _other = match other {
            Some(other) => Some(rig.open(other, &a.member, 3).await?),
            None => None,
        };
        let closes = room().context("no room")?;
        rooms.registry.close_page(&closes, a.member.id);
        assert_eq!(his.end().await?, Gone::Closed(code));
        assert_eq!(hers.end().await?, Gone::Closed(1013));
        zettel_test_support::until("the room is gone", async || Ok(room().is_none())).await?;
    }
    rig.stop().await
}

/// He opens as many tabs as he can, and then his friends do.
#[tokio::test]
async fn a_few_accounts_do_not_take_every_place() -> Result<()> {
    let sockets = 24;
    let setup = Setup {
        sockets,
        ..patient()
    };
    let rig = Rig::with(setup).await?;
    let a = &rig.world.a;
    let pages = [rig.pages.root, rig.pages.child, rig.pages.extended];
    let mut tabs = Vec::new();
    for person in [&a.member, &a.owner] {
        for client in 0..20 {
            let page = pages[client as usize % 3];
            let mut tab = PageClient::join(rig.at(page), person, Browser::new(client + 1)?).await?;
            tab.until(|tab| tab.gone.is_some() || tab.level().is_some())
                .await?;
            if tab.gone.is_some() {
                break;
            }
            tabs.push(tab);
        }
    }
    for number in 0..12 {
        let name = format!("Honest {number}");
        let honest = a.person(&rig.test_db, &name, WorkspaceRole::Member).await?;
        tabs.push(rig.open(pages[0], &honest, 50 + number).await?);
    }
    let mut closed = 0;
    while closed < 3 {
        for tab in tabs.iter_mut().filter(|tab| tab.gone.is_none()) {
            tab.listen(ms(20)).await?;
            if let Some(gone) = tab.gone {
                assert_eq!(gone, Gone::Closed(4429));
                closed += 1;
            }
        }
    }
    rig.stop().await
}

/// Eight tabs of somebody who may only read say all the time where they are.
#[tokio::test]
async fn cursors_come_as_often_as_an_editor_sends_them_and_no_oftener() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    let before = Instant::now();
    for clock in 1..=200 {
        let cursor = ben.browser.move_cursor(clock, "here")?;
        ben.send(cursor).await?;
    }
    ben.write("after all of them").await?;
    ben.saved().await?;
    // A hundred at once, and then 50 in a second.
    let took = before.elapsed();
    assert!(took > ms(1_900), "{took:?}");
    rig.stop().await
}

/// A plain member shares a page of her own again and again. Everybody in the workspace is looked up each time, and
/// what they type waits for that.
#[tokio::test]
async fn nobody_changes_access_all_the_time() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut crowd = Vec::new();
    for number in 0..100 {
        let name = format!("Person {number}");
        let person = a.person(&rig.test_db, &name, WorkspaceRole::Member).await?;
        for tab in 0..3 {
            let client = 1_000 + number * 3 + tab;
            crowd.push(rig.open(rig.pages.child, &person, client).await?);
        }
    }
    let mut ana = rig.open(page, &a.owner, 1).await?;
    let mut ben = rig.open(page, &a.member, 2).await?;
    let path = format!("/spaces/{}/access", rig.pages.team.id.0);
    let sharing = async {
        for number in 0.. {
            let level = ["view", "edit"][number % 2];
            let body = json!({
                "grantee": { "kind": "user", "user_id": a.guest.id },
                "change": { "change": "set", "level": level },
            });
            if let Err(error) = rig.send(&a.owner, Method::PUT, &path, body).await {
                assert!(error.to_string().contains("429"), "{error}");
                assert!(number >= 60, "after {number} already");
                break;
            }
        }
        anyhow::Ok(())
    };
    // As long as that goes on, she types, and he sees it.
    let typing = async {
        for _ in 0..60 {
            let entries = ben.browser.entries;
            ana.write("on and on").await?;
            ben.until(|ben| ben.browser.entries > entries).await?;
        }
        anyhow::Ok(())
    };
    tokio::try_join!(sharing, typing)?;
    drop(crowd);
    rig.stop().await
}
