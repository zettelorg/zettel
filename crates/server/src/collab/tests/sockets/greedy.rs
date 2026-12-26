//! What one account can do with many sockets, and what the others notice of it.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use futures_util::future::try_join_all;
use reqwest::Method;
use serde_json::json;
use zettel_api::WorkspaceRole;
use zettel_test_support::Browser;
use zettel_test_support::fixtures::Actor;
use zettel_test_support::page_client::{Gone, PageClient, connect};

use super::{MEMORY, Rig, ms};
use crate::Memory;
use crate::collab::Setup;
use crate::collab::memory::Owner;

const MIB: usize = 1 << 20;

/// Somebody with a slow line asks for a page, and reads nothing of it for now.
async fn slow(rig: &Rig, actor: &Actor, client: u32) -> Result<PageClient> {
    let opened = connect(rig.at(rig.pages.root), actor, 4 << 10).await?;
    let mut browser = Browser::new(client)?;
    let join = browser.join()?;
    let mut tab = PageClient {
        browser,
        stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    };
    tab.send(join).await?;
    Ok(tab)
}

async fn large_page(rig: &Rig) -> Result<PageClient> {
    let mut ana = rig.open(rig.pages.root, &rig.world.a.owner, 100).await?;
    for _ in 0..3 {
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
    let _ana = large_page(&rig).await?;
    let coming = (1..=8).map(|client| slow(&rig, &a.member, client));
    let mut his = try_join_all(coming).await?;
    // They all are at the point at which they wait for something.
    tokio::time::sleep(ms(500)).await;
    let before = Instant::now();
    let others = (10..15).map(|client| rig.open(rig.pages.root, &a.admin, client));
    let others = try_join_all(others).await?;
    let took = before.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(others[0].lines().len(), 3);
    rig.open(rig.pages.child, &a.admin, 1).await?;
    // And when he reads, he gets it too.
    his[7].until(|tab| tab.level().is_some()).await?;
    assert_eq!(his[7].lines().len(), 3);
    rig.stop().await
}

/// A window full of tabs comes back at once. The database has 20 connections for everybody.
#[tokio::test]
async fn an_account_reads_for_two_of_its_tabs_at_a_time() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let _open = rig.open(page, &a.owner, 100).await?;
    rig.store.hold_reads(true);
    let join = async |actor: &Actor, client: u32| {
        PageClient::join(rig.at(page), actor, Browser::new(client)?).await
    };
    let mut tabs = Vec::new();
    for client in 1..=8 {
        tabs.push(join(&a.member, client).await?);
    }
    tokio::time::sleep(ms(300)).await;
    assert_eq!(rig.store.readers(), 2);
    tabs.push(join(&a.admin, 9).await?);
    tokio::time::sleep(ms(300)).await;
    assert_eq!(rig.store.readers(), 3, "somebody else waits for them");
    rig.store.hold_reads(false);
    for tab in &mut tabs {
        tab.until(|tab| tab.level().is_some()).await?;
    }
    rig.stop().await
}

/// A server so small that what they have not read is all that there is.
#[tokio::test]
async fn whoever_reads_too_slowly_is_cut_off_when_others_need_the_memory() -> Result<()> {
    let setup = Setup::new(Memory::from_mib(427));
    let rig = Rig::with(setup).await?;
    let a = &rig.world.a;
    let ana = large_page(&rig).await?;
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
    // The first ones have had five seconds before the rest of these has waited for long.
    let before = Instant::now();
    let more = (20..24).map(|client| slow(&rig, &a.member, client));
    let mut more = try_join_all(more).await?;
    let ben = rig.open(rig.pages.root, &a.admin, 30).await?;
    assert_eq!(ben.lines(), ana.lines());
    let took = before.elapsed();
    assert!(took < Duration::from_secs(12), "{took:?}");
    // One tab of his after the other has it.
    let reading = more
        .iter_mut()
        .map(|tab| tab.until(|tab| tab.level().is_some()));
    try_join_all(reading).await?;
    rig.stop().await
}

/// On a slow line, all of his tabs are slow. They come one after the other, and none of them is given up for another.
#[tokio::test]
async fn nobody_loses_a_tab_to_another_one_of_their_own() -> Result<()> {
    let rig = Rig::with(Setup::new(Memory::from_mib(427))).await?;
    let a = &rig.world.a;
    let _ana = large_page(&rig).await?;
    let coming = (1..=8).map(|client| slow(&rig, &a.member, client));
    let mut tabs = try_join_all(coming).await?;
    // Longer than others would wait for them.
    tokio::time::sleep(ms(7_000)).await;
    let reading = tabs
        .iter_mut()
        .map(|tab| tab.until(|tab| tab.level().is_some()));
    try_join_all(reading).await?;
    rig.stop().await
}

/// Many people open a page that takes long to make for each of them. Whoever types there waits for one of them, and
/// not for all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whoever_types_waits_for_one_document_and_not_for_all() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 100).await?;
    let line = "forty letters of what somebody has pasted";
    for _ in 0..3 {
        ana.browser.paste(&[line; 5_000])?;
        ana.send_all().await?;
        ana.saved().await?;
    }
    let cleo = a.person(&rig.test_db, "Cleo", WorkspaceRole::Member);
    let cleo = cleo.await?;
    // So that they all ask for it at the same moment.
    rig.store.hold_reads(true);
    let mut tabs = Vec::new();
    for client in 0..24 {
        let person = [&a.member, &a.admin, &cleo][client as usize / 8];
        tabs.push(PageClient::join(rig.at(page), person, Browser::new(client + 1)?).await?);
    }
    tokio::time::sleep(ms(500)).await;
    rig.store.hold_reads(false);
    tokio::time::sleep(ms(300)).await;
    let before = Instant::now();
    let typing = async {
        ana.browser.type_line("in between")?;
        ana.send_all().await?;
        ana.saved().await?;
        anyhow::Ok(before.elapsed())
    };
    // They do not look at it, or this program would be busy with that all the time.
    let coming = tabs.iter_mut().map(PageClient::skip_to_ready);
    let coming = async {
        try_join_all(coming).await?;
        anyhow::Ok(before.elapsed())
    };
    let (typed, all) = tokio::try_join!(typing, coming)?;
    println!("typed after {typed:?}, everybody was there after {all:?}");
    assert!(typed * 2 < all, "{typed:?} of {all:?}");
    rig.stop().await
}

/// He opens as many tabs as he can, and then his friends do.
#[tokio::test]
async fn a_few_accounts_do_not_take_every_place() -> Result<()> {
    let sockets = 24;
    let setup = Setup::new(MEMORY);
    let rig = Rig::with(Setup { sockets, ..setup }).await?;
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
    for tab in &mut tabs {
        tab.listen(ms(20)).await?;
        if let Some(gone) = tab.gone {
            assert_eq!(gone, Gone::Closed(4429));
            closed += 1;
        }
    }
    assert!((3..=12).contains(&closed), "{closed} of {}", tabs.len());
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
    assert!(took > ms(1_900) && took < ms(4_000), "{took:?}");
    rig.stop().await
}

/// A plain member shares a page of her own again and again. Everybody in the workspace is looked up each time, and
/// what they type waits for that.
#[tokio::test]
async fn whoever_changes_access_all_the_time_slows_nobody_down() -> Result<()> {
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
        let (mut changes, mut refused) = (0, 0);
        for number in 0..150 {
            let level = ["view", "edit"][number % 2];
            let body = json!({
                "grantee": { "kind": "user", "user_id": a.guest.id },
                "change": { "change": "set", "level": level },
            });
            match rig.send(&a.owner, Method::PUT, &path, body).await {
                Ok(()) => changes += 1,
                Err(error) => {
                    assert!(error.to_string().contains("429"), "{error}");
                    refused += 1;
                }
            }
        }
        anyhow::Ok((changes, refused))
    };
    let typing = async {
        let mut took = Vec::new();
        for _ in 0..100 {
            let before = Instant::now();
            let entries = ben.browser.entries;
            ana.write("on and on").await?;
            ben.until(|ben| ben.browser.entries > entries).await?;
            took.push(before.elapsed());
        }
        took.sort_unstable();
        anyhow::Ok(took)
    };
    let ((changes, refused), took) = tokio::try_join!(sharing, typing)?;
    println!(
        "{changes} changes, {refused} refused, p50 {:?}, p95 {:?}",
        took[50], took[95]
    );
    assert!(
        (60..90).contains(&changes) && refused > 50,
        "{changes}, {refused}"
    );
    assert!(took[95] < ms(400), "{took:?}");
    drop(crowd);
    rig.stop().await
}
