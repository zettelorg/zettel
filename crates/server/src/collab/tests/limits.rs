//! What one account can use up, and what others notice of it.

use std::time::Duration;

use anyhow::Result;
use tokio::time::Instant;
use zettel_api::{EditRefusal, PageServerMessage, UserId};
use zettel_collab::{CloseReason, EditRefused, Plan, StoredBody};
use zettel_doc::engine::{ClientId, DocEngine as _, Edit, Element, OctoEngine, TextRun};
use zettel_doc::schema::engine_config;
use zettel_test_support::Browser;
use zettel_test_support::fixtures::paragraph;

use super::rig::{Rig, Tab, ms, stored};
use super::store::Fate;
use crate::collab::ledger::Owner;
use crate::collab::settle::load;
use crate::collab::stored_bytes;

const MIB: usize = 1 << 20;

fn refusal(tab: &Tab) -> Option<EditRefusal> {
    tab.browser.said.iter().find_map(|message| match message {
        PageServerMessage::Refused { reason, .. } => Some(*reason),
        PageServerMessage::Ready { .. }
        | PageServerMessage::Level { .. }
        | PageServerMessage::Storage { .. } => None,
    })
}

#[tokio::test]
async fn nothing_more_is_read_from_whoever_is_far_ahead_of_the_saves() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(0, 2).await?;
    ana.write("start").await?;
    ana.saved().await?;
    rig.store.decide(|_| Fate::Slow(ms(100)));
    for _ in 0..600 {
        ana.browser.type_into_first("x")?;
    }
    ana.send_all().await?;
    tokio::time::sleep(ms(1)).await;
    assert!(!ana.signs.is_reading(), "she is read on");
    // Another tab of hers is not read either, and somebody else is.
    let second = rig.reserve(0, ana.account, Browser::new(3)?).await?;
    tokio::time::sleep(ms(1)).await;
    assert!(!second.signs.is_reading() && ben.signs.is_reading());
    let before = Instant::now();
    ben.write("in between").await?;
    ben.saved().await?;
    assert!(before.elapsed() <= ms(250), "{:?}", before.elapsed());
    ana.saved().await?;
    ana.signs.may_read().await;
    assert!(second.signs.is_reading());
    Ok(())
}

#[tokio::test]
async fn an_account_has_16_mib_unsaved_on_all_pages_and_others_notice_nothing() -> Result<()> {
    let rig = Rig::new(4).await?;
    let mallory = UserId::generate();
    let mut tabs = Vec::new();
    for page in 0..3 {
        let browser = Browser::new(u32::try_from(page)? + 1)?;
        tabs.push(rig.join(page, mallory, browser).await?);
    }
    let mut ana = rig.open(3, 9).await?;
    rig.store.decide(|_| Fate::Hangs);
    let large = "x".repeat(6 * MIB);
    tabs[0].write(&large).await?;
    tabs[1].write(&large).await?;
    tokio::time::sleep(ms(1)).await;
    let held = &rig.rooms().budgets.held;
    assert!(held.taken(Owner::Account(mallory)) >= 12 * MIB);
    let refused = tabs[2].write(&large).await.err();
    assert_eq!(
        refused.map(|error| error.to_string()).as_deref(),
        Some("there is no room for it")
    );
    ana.write(&large).await?;
    rig.store.decide(|_| Fate::Stored);
    ana.saved().await?;
    tabs[0].saved().await?;
    tabs[1].saved().await?;
    // What is saved makes room again, for the browser that comes back with it.
    let last = tabs.pop().unwrap();
    let mut last = rig.join(2, mallory, last.browser).await?;
    last.saved().await?;
    tokio::time::sleep(ms(1)).await;
    assert_eq!(held.taken(Owner::Account(mallory)), 0);
    Ok(())
}

#[tokio::test]
async fn whoever_breaks_pages_can_only_read_everywhere_for_a_while() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mallory = UserId::generate();
    let mut here = rig.join(0, mallory, Browser::new(1)?).await?;
    let mut there = rig.join(1, mallory, Browser::new(2)?).await?;
    let mut ana = rig.open(1, 3).await?;
    let budgets = &rig.rooms().budgets;
    for _ in 0..3 {
        budgets.strike(mallory, crate::collab::now());
    }
    tokio::time::sleep(ms(1)).await;
    for tab in [&mut here, &mut there] {
        tab.write("not now").await?;
        tab.until(|tab| refusal(tab) == Some(EditRefusal::Paused))
            .await?;
        assert_eq!(tab.closed, None, "reading is allowed");
    }
    ana.write("as always").await?;
    ana.saved().await?;
    // When one is back, the sockets are closed, so that their browsers send again what was refused.
    let before = Instant::now();
    assert_eq!(here.end().await?, CloseReason::Restarting);
    let waited = before.elapsed().as_secs();
    assert!((199..=200).contains(&waited), "{waited} s");
    let mut here = rig.join(0, mallory, here.browser).await?;
    here.saved().await?;
    assert_eq!(there.end().await?, CloseReason::Restarting);
    Ok(())
}

/// Every page view that types has an id of its own, and nobody can use up those of a page alone.
#[tokio::test]
async fn after_300_new_client_ids_an_account_can_only_read_this_page() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mallory = UserId::generate();
    for client in 1..=300 {
        let mut tab = rig.join(0, mallory, Browser::new(client)?).await?;
        tab.write("one more").await?;
    }
    let mut next = rig.join(0, mallory, Browser::new(301)?).await?;
    next.write("too many").await?;
    next.until(|tab| refusal(tab) == Some(EditRefusal::Paused))
        .await?;
    let mut elsewhere = rig.join(1, mallory, Browser::new(301)?).await?;
    elsewhere.write("fine").await?;
    elsewhere.saved().await?;
    let mut ana = rig.open(0, 302).await?;
    ana.write("fine too").await?;
    ana.saved().await?;
    assert_eq!(stored(&rig, 0), 301);
    Ok(())
}

#[tokio::test]
async fn the_log_of_an_account_has_an_end_for_the_day() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut mallory = rig.open(0, 66).await?;
    let mut ana = rig.open(0, 1).await?;
    // As if most of it had been used on other pages.
    let budgets = &rig.rooms().budgets;
    assert!(budgets.log(mallory.account, (256 << 10) - 2, crate::collab::now()));
    mallory.write(&"x".repeat(3 << 10)).await?;
    assert_eq!(mallory.end().await?, CloseReason::Busy);
    ana.write("unaffected").await?;
    ana.saved().await?;
    assert_eq!(stored(&rig, 0), 1);
    Ok(())
}

/// Nothing new, over and over. A socket may do that 1,000 times, and an account has many sockets.
/// A program writes as much as a person could type in years, and it is the same log.
#[tokio::test]
async fn what_programs_add_counts_as_what_their_owner_types() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mallory = UserId::generate();
    let line = || Plan::append(vec![paragraph("more")], drop);
    let page = rig.collab.open(rig.bodies[0], mallory).await.unwrap();
    for mib in [100, 100, 56] {
        page.edit(mib * MIB, line()).await.unwrap();
    }
    assert_eq!(page.edit(MIB, line()).await, Err(EditRefused::Busy));
    // On every page, and for nobody else.
    let other = rig.collab.open(rig.bodies[1], mallory).await.unwrap();
    assert_eq!(other.edit(MIB, line()).await, Err(EditRefused::Busy));
    let ana = rig.collab.open(rig.bodies[0], UserId::generate()).await;
    ana.unwrap().edit(MIB, line()).await.unwrap();
    assert_eq!(stored(&rig, 0), 4);
    // Some of it is back after a while.
    tokio::time::sleep(Duration::from_secs(60)).await;
    page.edit(MIB, line()).await.unwrap();
    Ok(())
}

#[tokio::test]
async fn whoever_repeats_too_much_is_closed_on_that_page() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut mallory = rig.open(0, 66).await?;
    let budgets = &rig.rooms().budgets;
    assert!(budgets.repeat(mallory.account, 256 * MIB - 2_048, crate::collab::now()));
    mallory.write("once").await?;
    mallory.saved().await?;
    for _ in 0..20 {
        mallory.browser.repeat_last()?;
    }
    mallory.send_all().await?;
    assert_eq!(mallory.end().await?, CloseReason::Busy);
    Ok(())
}

/// Ana has one large page open too many. Others open theirs, and she can again when one of hers is closed.
#[tokio::test]
async fn an_account_cannot_have_every_large_page_open() -> Result<()> {
    let rig = Rig::new(5).await?;
    let ana = UserId::generate();
    let mut tabs = Vec::new();
    for page in 0..3 {
        let mut tab = rig.join(page, ana, Browser::new(1)?).await?;
        tab.write(&"x".repeat(7 * MIB)).await?;
        tab.saved().await?;
        tabs.push(tab);
    }
    let mut large = rig.open(3, 1).await?;
    large.write(&"x".repeat(7 * MIB)).await?;
    large.saved().await?;
    drop(large);
    tokio::time::sleep(Duration::from_secs(120)).await;
    let refused = rig.join(3, ana, Browser::new(2)?).await.err();
    let refused = refused.map(|error| error.to_string());
    assert_eq!(refused.as_deref(), Some("the room is over: Busy"));
    rig.open(3, 3).await?;
    tokio::time::sleep(Duration::from_secs(120)).await;
    tabs.pop();
    tokio::time::sleep(Duration::from_secs(120)).await;
    rig.join(3, ana, Browser::new(4)?).await?;
    Ok(())
}

/// He has stopped reading, and what waits for him is in the memory of the server.
#[tokio::test]
async fn what_waits_for_whoever_reads_slowly_is_counted() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let ben = rig.open(0, 2).await?;
    let held = &rig.rooms().budgets.held;
    for _ in 0..3 {
        ana.write(&"x".repeat(5 * MIB)).await?;
        ana.saved().await?;
    }
    tokio::time::sleep(ms(200)).await;
    assert!(held.taken(Owner::All) >= 15 * MIB);
    drop(ben);
    tokio::time::sleep(ms(200)).await;
    assert!(held.taken(Owner::All) < 8 * MIB);
    Ok(())
}

/// The cap on open documents counts the bytes that are stored, and says what that is in memory. It is a little
/// more or less each time.
#[test]
fn a_document_takes_no_more_memory_than_the_cap_counts_on() {
    for (blocks, letters) in [(500, 200), (2_000, 40), (4_000, 1)] {
        let mut document = OctoEngine::create(ClientId::random(), engine_config()).unwrap();
        let text = "x".repeat(letters);
        let nodes = (0..blocks).map(|number| {
            let mut block = Element::new("textBlock").with_child(TextRun::new(&text));
            let id = format!("b{number:010}");
            block.attributes.insert("id".to_owned(), id.into());
            block.into()
        });
        let nodes = nodes.collect();
        let all = Edit::ReplaceAll { nodes };
        document.edit(document.revision(), &all).unwrap();
        let body = StoredBody {
            snapshot: Some(document.encode_snapshot().unwrap().into_bytes().into()),
            log: Vec::new(),
        };
        let mut loaded = None;
        let taken = allocation_counter::measure(|| loaded = Some(load(&body).unwrap()));
        let taken = usize::try_from(taken.bytes_current).unwrap();
        let times = taken.div_ceil(stored_bytes(&body));
        assert!(
            times <= 20,
            "{blocks} lines of {letters}: {times} times as much"
        );
        drop(loaded);
    }
}

/// Everything that rooms hold is counted, and comes back when they go.
#[tokio::test]
async fn what_rooms_hold_is_counted_and_comes_back() -> Result<()> {
    let rig = Rig::new(20).await?;
    let mut tabs = Vec::new();
    for page in 0..20 {
        let mut tab = rig.open(page, 1).await?;
        tab.write(&"x".repeat(100_000)).await?;
        tab.saved().await?;
        tabs.push(tab);
    }
    let budgets = &rig.rooms().budgets;
    let (held, documents) = (&budgets.held, &budgets.documents);
    assert!(
        held.taken(Owner::All) >= 20 * 100_000,
        "the entries for whoever catches up"
    );
    assert!(documents.taken(Owner::All) >= 20 * 100_000);
    let of_one = documents.taken(Owner::Account(tabs[0].account));
    assert!((100_000..110_000).contains(&of_one), "{of_one}");
    // Cursors are not in the document, though they come all day long.
    for clock in 1..=200 {
        let cursor = tabs[0].browser.move_cursor(clock, &"x".repeat(900))?;
        tabs[0].send(cursor).await?;
    }
    tokio::time::sleep(Duration::from_secs(20)).await;
    let now = documents.taken(Owner::Account(tabs[0].account));
    assert!(now <= of_one, "{now} instead of {of_one}");
    drop(tabs);
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(
        (held.taken(Owner::All), documents.taken(Owner::All)),
        (0, 0)
    );
    Ok(())
}
