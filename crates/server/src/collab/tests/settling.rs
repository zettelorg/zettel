//! What is made of pages in the background.

use std::time::Duration;

use anyhow::Result;
use tokio::time::Instant;
use zettel_api::{AccessLevel, PageServerMessage, UserId, VersionCause};
use zettel_collab::{CloseReason, Generation, LogEntry, LogSeq, Note, Policy, StoredBody};
use zettel_db::body::{Behind, Damage, Needs};
use zettel_doc::engine::{ClientId, UnseenText};
use zettel_test_support::{Browser, lines, passes};

use super::rig::{Rig, Tab, ms};
use crate::collab::TimeAlone;
use crate::collab::settle::load;

use super::page::Page;

fn page<T>(rig: &Rig, number: usize, look: impl FnOnce(&mut Page) -> T) -> T {
    rig.store.page(rig.bodies[number].page_id(), look)
}

fn stored_lines(content: &StoredBody) -> Vec<String> {
    lines(&load(content).unwrap()).unwrap()
}

#[tokio::test]
async fn while_somebody_types_a_page_is_settled_every_ten_seconds() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let before = Instant::now();
    while before.elapsed() < Duration::from_secs(60) {
        ana.write("on and on").await?;
        ana.listen(ms(500)).await?;
    }
    let settled = page(&rig, 0, |page| page.projections.len());
    assert!((5..=7).contains(&settled), "{settled} times in a minute");
    ana.write("the end").await?;
    ana.listen(ms(1_200)).await?;
    page(&rig, 0, |page| {
        let last = page.projections.last().unwrap();
        assert_eq!(last.at.seq, page.last().seq);
        assert_eq!(
            last.content.text().to_stored().lines().next(),
            Some("the end")
        );
        // The first version is kept, and the next one ten minutes later, or when she goes.
        assert_eq!(page.revisions.len(), 1);
        assert_eq!(page.revisions[0].cause, VersionCause::Auto);
        assert_eq!(page.snapshot, None, "the log is short");
    });
    Ok(())
}

/// Somebody who replaces the text keeps a version, and takes it back if somebody else was faster. One that is made when
/// the page settles would name only those who have written since that one, which is gone a moment later.
#[tokio::test]
async fn a_version_waits_until_one_that_may_be_taken_back_is_certain() -> Result<()> {
    let rig = Rig::new(1).await?;
    let turn = rig.collab.version_turn(rig.bodies[0]).await;
    let mut ana = rig.open(0, 1).await?;
    ana.write("one").await?;
    ana.saved().await?;
    ana.listen(Duration::from_secs(20)).await?;
    page(&rig, 0, |page| {
        assert!(!page.projections.is_empty(), "what is read does not wait");
        assert!(page.revisions.is_empty(), "a version rests on another one");
    });
    drop(turn);
    ana.listen(Duration::from_secs(20)).await?;
    page(&rig, 0, |page| assert_eq!(page.revisions.len(), 1));
    Ok(())
}

/// Somebody has a page alone, and it settles meanwhile with memory that they or others may be waiting for. It waits for
/// neither the room nor the turn: what there is to read is stored, and the memory and its place are free again.
#[tokio::test]
async fn a_page_that_settles_holds_no_memory_while_somebody_has_it_alone() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write("one").await?;
    ana.saved().await?;
    let body = rig.bodies[0];
    let theirs = rig.collab.open(body, UserId::generate()).await.unwrap();
    let memory = theirs.memory_for(100).await.unwrap();
    let turn = rig.collab.version_turn(body).await;
    let time = TimeAlone::default();
    let alone = theirs.alone(memory, &time).await.unwrap();
    ana.listen(Duration::from_secs(4)).await?;
    page(&rig, 0, |page| {
        assert!(!page.projections.is_empty(), "it waits for the room");
        assert!(page.revisions.is_empty());
    });
    // For a page that needs all that there is, before anybody else goes on.
    let (jobs, settling) = (&rig.rooms().pools.jobs, &rig.rooms().budgets.settling);
    let all = tokio::time::timeout(ms(500), jobs.claim_bytes(jobs.size())).await;
    assert!(
        all.is_ok(),
        "the memory is in the hand of somebody who waits"
    );
    assert_eq!(settling.available_permits(), 3);
    drop((all, alone, turn));
    ana.listen(Duration::from_secs(30)).await?;
    page(&rig, 0, |page| assert_eq!(page.revisions.len(), 1));
    Ok(())
}

#[tokio::test]
async fn a_long_log_becomes_a_snapshot_with_the_same_text() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    for _ in 0..3 {
        ana.write(&"x".repeat(30_000)).await?;
    }
    ana.saved().await?;
    let typed = page(&rig, 0, |page| stored_lines(&page.content()));
    ana.listen(Duration::from_secs(2)).await?;
    page(&rig, 0, |page| {
        assert_eq!(page.snapshot_at.seq.get(), 3);
        assert!(page.content().log.is_empty());
        assert_eq!(stored_lines(&page.content()), typed);
    });
    // The room knows, and does not ask for another one.
    let snapshot = page(&rig, 0, |page| page.snapshot.clone());
    ana.write("a little more").await?;
    ana.listen(Duration::from_secs(30)).await?;
    assert_eq!(page(&rig, 0, |page| page.snapshot.clone()), snapshot);
    Ok(())
}

/// The room holds something else than what is stored, which nothing should ever lead to.
#[tokio::test]
async fn a_snapshot_is_not_stored_if_the_room_has_another_document() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(1, 2).await?;
    ben.write("something else").await?;
    ben.saved().await?;
    let other = page(&rig, 1, |page| page.rows[&1].data.clone());
    ana.write(&"x".repeat(70_000)).await?;
    ana.saved().await?;
    page(&rig, 0, |page| page.rows.get_mut(&1).unwrap().data = other);
    ana.listen(Duration::from_secs(5)).await?;
    page(&rig, 0, |page| {
        assert_eq!(page.opened, 2, "the room did not read it again");
        assert_eq!((&page.snapshot, page.projections.len()), (&None, 0));
    });
    // It goes on with what is stored.
    let next = rig.open(0, 3).await?;
    assert_eq!(next.lines(), ["something else"]);
    Ok(())
}

#[tokio::test]
async fn a_page_that_cannot_be_settled_is_tried_again_and_holds_up_nobody() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write("one").await?;
    ana.saved().await?;
    rig.store.go_away(true);
    ana.listen(Duration::from_secs(5)).await?;
    assert_eq!(page(&rig, 0, |page| page.projections.len()), 0);
    rig.store.go_away(false);
    ana.listen(Duration::from_secs(12)).await?;
    assert_eq!(page(&rig, 0, |page| page.projections.len()), 1);
    Ok(())
}

/// A page with so many client ids starts over as soon as nobody is there, or with people on it if there are
/// too many.
fn few_clients() -> Policy {
    Policy {
        many_clients: 3,
        too_many_clients: 5,
        ..Policy::default()
    }
}

async fn type_as(rig: &Rig, client: u32) -> Result<Tab> {
    let mut tab = rig.open(0, client).await?;
    tab.write(&format!("by {client}")).await?;
    tab.saved().await?;
    Ok(tab)
}

#[tokio::test]
async fn a_page_with_many_clients_gets_a_new_document_when_nobody_is_there() -> Result<()> {
    let rig = Rig::with_policy(1, few_clients()).await?;
    for client in 1..=4 {
        drop(type_as(&rig, client).await?);
    }
    passes(Duration::from_secs(5)).await;
    page(&rig, 0, |page| {
        assert_eq!(page.generation, Generation::new(2));
        assert_eq!(
            page.revisions.last().unwrap().cause,
            VersionCause::BeforeRestart
        );
        assert_eq!(
            stored_lines(&page.content()),
            ["by 4", "by 3", "by 2", "by 1"]
        );
    });
    let ana = rig.open(0, 9).await?;
    assert_eq!(ana.lines().len(), 4);
    Ok(())
}

/// It has its new document, and nobody was told. A room with the old one could never save again.
#[tokio::test]
async fn a_page_that_starts_over_without_an_answer_finds_out() -> Result<()> {
    let rig = Rig::with_policy(1, few_clients()).await?;
    rig.store.lose_restarts();
    for client in 1..=4 {
        drop(type_as(&rig, client).await?);
    }
    passes(Duration::from_secs(5)).await;
    assert!(
        !rig.rooms().registry.has(rig.bodies[0]),
        "the old room goes on"
    );
    let mut ana = rig.open(0, 9).await?;
    ana.write("in the new document").await?;
    ana.saved().await?;
    let generation = page(&rig, 0, |page| page.generation);
    assert_eq!(generation, Generation::new(2));
    Ok(())
}

/// The database waits for its copies with the new document, for as long as they are away. All that time it shows the old
/// one. Whoever were let back into that would type for nothing.
#[tokio::test]
async fn nobody_is_let_back_in_before_it_is_certain_which_document_a_page_has() -> Result<()> {
    let rig = Rig::with_policy(1, few_clients()).await?;
    rig.store.hold_restarts();
    let mut tabs = Vec::new();
    for client in 1..=5 {
        tabs.push(type_as(&rig, client).await?);
    }
    let mut ana = tabs.pop().unwrap();
    let id = rig.bodies[0].page_id();
    passes(Duration::from_secs(60)).await;
    assert!(rig.store.is_landing(id), "it does not start over");
    assert!(rig.rooms().registry.has(rig.bodies[0]), "the room is over");
    rig.store.land();
    // With the old document it would never hear that.
    assert_eq!(ana.end().await?, CloseReason::StartedOver);
    assert_eq!(ana.browser.unsettled(), 0);
    let may_edit = PageServerMessage::Level {
        level: AccessLevel::Edit,
    };
    let view = PageServerMessage::Level {
        level: AccessLevel::View,
    };
    let mut said = ana.browser.said.iter();
    let last = said.rfind(|said| [&may_edit, &view].contains(said));
    assert_eq!(last, Some(&view), "she was told that she may type again");
    let mut again = rig.join(0, ana.account, Browser::new(77)?).await?;
    assert_eq!(again.lines().len(), 5);
    again.write("in the new document").await?;
    again.saved().await?;
    page(&rig, 0, |page| {
        assert_eq!(page.generation, Generation::new(2));
        assert_eq!(stored_lines(&page.content()).len(), 6);
    });
    Ok(())
}

#[tokio::test]
async fn whoever_is_there_when_a_page_starts_over_loses_nothing() -> Result<()> {
    let rig = Rig::with_policy(1, few_clients()).await?;
    let mut tabs = Vec::new();
    for client in 1..=5 {
        tabs.push(type_as(&rig, client).await?);
    }
    let mut ana = tabs.pop().unwrap();
    assert_eq!(ana.end().await?, CloseReason::StartedOver);
    let view = PageServerMessage::Level {
        level: AccessLevel::View,
    };
    assert!(
        ana.browser.said.contains(&view),
        "nobody told her to stop typing"
    );
    assert_eq!(ana.browser.unsettled(), 0);
    page(&rig, 0, |page| {
        assert_eq!(page.generation, Generation::new(2));
        assert_eq!(stored_lines(&page.content()).len(), 5);
    });
    let again = rig.join(0, ana.account, Browser::new(77)?).await?;
    assert_eq!(again.lines().len(), 5);
    Ok(())
}

/// What a server that was killed has left: a page that is only in the log, and one with text that has to go
/// back.
#[tokio::test]
async fn a_new_server_finishes_what_the_last_one_has_left() -> Result<()> {
    let rig = Rig::new(3).await?;
    for number in 0..3 {
        let mut tab = rig.open(number, 1).await?;
        tab.write("left behind").await?;
        tab.saved().await?;
    }
    let lost = Note::from(UnseenText {
        client: ClientId::new(7).unwrap(),
        clocks: vec![0..2, 2..4],
        text: "lost".to_owned(),
        element: Some("textBlock".to_owned()),
        block: None,
        after: None,
    });
    page(&rig, 1, |page| page.notes.insert(lost.key, lost));
    let behind = |number: usize, needs| Behind {
        body: rig.bodies[number],
        needs,
    };
    rig.store.owe(vec![
        behind(0, Needs::Settling),
        behind(1, Needs::Room),
        // Somebody has it open there, so nobody else sees to it.
        behind(2, Needs::Settling),
    ]);
    let next = rig.next_server();
    let _open = next.open(2, 2).await?;
    passes(ms(500)).await;
    page(&next, 0, |page| {
        assert_eq!(page.projections.len(), 1);
        assert_eq!((page.snapshot_at.seq.get(), page.revisions.len()), (1, 1));
    });
    assert!(next.rooms().registry.has(rig.bodies[1]));
    passes(Duration::from_secs(90)).await;
    page(&next, 1, |page| {
        assert!(page.notes.is_empty());
        assert_eq!(page.projections.last().unwrap().at.seq, page.last().seq);
        assert_eq!(stored_lines(&page.content()), ["left behind", "lost"]);
    });
    assert!(!next.rooms().registry.has(rig.bodies[1]), "it stays open");
    assert!(rig.store.cleaned() > 0);
    assert!(rig.store.thinned() > 0);
    Ok(())
}

/// The next look would be in an hour.
#[tokio::test]
async fn what_a_server_could_not_look_for_is_looked_for_again_soon() -> Result<()> {
    let rig = Rig::new(1).await?;
    rig.store.go_away(true);
    let next = rig.next_server();
    passes(Duration::from_secs(30)).await;
    assert_eq!(rig.store.cleaned(), 0, "nothing answers");
    rig.store.go_away(false);
    passes(Duration::from_secs(60)).await;
    assert!(rig.store.cleaned() > 0);
    assert!(rig.store.thinned() > 0);
    drop(next);
    Ok(())
}

#[tokio::test]
async fn a_page_that_turns_out_to_be_unreadable_is_marked() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write("fine").await?;
    ana.saved().await?;
    page(&rig, 0, |page| {
        page.rows.get_mut(&1).unwrap().data = vec![9, 9].into();
    });
    assert_eq!(ana.end().await?, CloseReason::Unreadable);
    let damage = page(&rig, 0, |page| page.damage.unwrap().damage);
    assert_eq!(damage, Damage::Log);
    Ok(())
}

/// Bodies for which the database says that they are behind although the store refuses them.
#[tokio::test]
async fn the_sweep_goes_on_after_a_page_that_fails() -> Result<()> {
    let rig = Rig::new(2).await?;
    let bodies = [0, 1].map(|number| rig.bodies[number]);
    page(&rig, 0, |page| {
        page.snapshot = Some(vec![7].into());
        page.snapshot_at = LogEntry {
            seq: LogSeq::new(1),
            ..page.snapshot_at
        };
    });
    let mut tab = rig.open(1, 1).await?;
    tab.write("left behind").await?;
    tab.saved().await?;
    let needs = Needs::Settling;
    rig.store
        .owe(bodies.map(|body| Behind { body, needs }).to_vec());
    let next = rig.next_server();
    passes(ms(500)).await;
    assert_eq!(page(&next, 1, |page| page.projections.len()), 1);
    assert!(page(&next, 0, |page| page.damage.is_some()));
    Ok(())
}
