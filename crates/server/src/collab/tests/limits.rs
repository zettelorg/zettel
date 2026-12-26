//! What one account can use up, and what others notice of it.

use anyhow::Result;
use tokio::time::Instant;
use zettel_api::{EditRefusal, PageServerMessage, UserId};
use zettel_collab::CloseReason;
use zettel_test_support::Browser;

use super::rig::{Rig, Tab, ms, stored};
use super::store::Fate;

const MIB: usize = 1 << 20;

pub(super) fn refusal(tab: &Tab) -> Option<EditRefusal> {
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
    let page = rig.collab.open(rig.bodies[0], mallory).await.unwrap();
    for mib in [100, 100, 56] {
        page.spend(mib * MIB).unwrap();
    }
    let wait = page.spend(MIB).unwrap_err();
    assert!((ms(56_000)..ms(57_000)).contains(&wait), "{wait:?}");
    // On every page, for programs and for people, and for nobody else.
    let other = rig.collab.open(rig.bodies[1], mallory).await.unwrap();
    assert_eq!(other.spend(MIB), Err(wait));
    let mut tab = rig.join(0, mallory, Browser::new(1)?).await?;
    tab.write("typed").await?;
    assert_eq!(tab.end().await?, CloseReason::Busy);
    let ana = rig.collab.open(rig.bodies[0], UserId::generate()).await;
    ana.unwrap().spend(MIB).unwrap();
    tokio::time::sleep(wait).await;
    page.spend(MIB).unwrap();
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

/// He deletes a block of which he does not know how much others have written into it. All of that is stored a second
/// time when it is put back, and he has sent a few bytes.
#[tokio::test]
async fn text_that_is_put_back_counts_for_whoever_had_deleted_it() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write("known to both").await?;
    ana.saved().await?;
    let mallory = UserId::generate();
    let away = rig.join(0, mallory, Browser::new(66)?).await?;
    let mut browser = away.browser;
    ana.browser.type_into_first(&"only hers ".repeat(100_000))?;
    ana.send_all().await?;
    ana.saved().await?;
    browser.delete_first()?;
    let budgets = &rig.rooms().budgets;
    assert!(budgets.log(mallory, (256 << 10) - 20, crate::collab::now()));
    let mut back = rig.join(0, mallory, browser).await?;
    assert_eq!(back.end().await?, CloseReason::Busy);
    ana.until(|ana| ana.lines().iter().any(|line| line.contains("only hers")))
        .await?;
    ana.write("unaffected").await?;
    ana.saved().await
}
