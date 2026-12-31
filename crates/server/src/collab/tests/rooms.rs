//! When rooms open and close, and what becomes of them when something breaks.

use std::time::Duration;

use anyhow::Result;
use futures_util::future::join_all;
use tokio::time::timeout;
use zettel_api::{AccessLevel, EditRefusal as Refused, PageServerMessage, UserId};
use zettel_collab::frames::ClientFrame;
use zettel_collab::{CloseReason, EditRefused, Generation, Have, OriginalUpdate, Plan, Policy};
use zettel_db::body::{Damage, DamagedBody};
use zettel_doc::blocks::write;
use zettel_doc::engine::{Edit, EditRefusal, NodePath, TextRun};
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::{Browser, passes};

use super::limits::refusal;
use super::rig::{Rig, ms, point_of, stored};
use super::store::{At, Door, Fate};
use crate::collab::{TimeAlone, Way};

fn opened(rig: &Rig, page: usize) -> usize {
    rig.store
        .page(rig.bodies[page].page_id(), |page| page.opened)
}

#[tokio::test]
async fn fifty_people_at_once_load_a_page_once() -> Result<()> {
    let rig = Rig::new(1).await?;
    rig.store.door(At::Reads, Door::Shut);
    let coming = (1..=50).map(|client| rig.open(0, client));
    let (tabs, ()) = tokio::join!(join_all(coming), async {
        passes(ms(100)).await;
        rig.store.door(At::Reads, Door::Open);
    });
    let mut tabs = tabs.into_iter().collect::<Result<Vec<_>>>()?;
    assert_eq!(opened(&rig, 0), 1);
    tabs[0].write("Hello everybody").await?;
    for tab in &mut tabs {
        tab.until(|tab| tab.lines().len() == 1).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_room_goes_a_minute_after_the_last_one_has_left() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write("Hello").await?;
    ana.saved().await?;
    passes(Duration::from_secs(600)).await;
    assert!(
        rig.rooms().registry.has(rig.bodies[0]),
        "she is still there"
    );
    drop(ana);
    passes(Duration::from_secs(55)).await;
    assert!(rig.rooms().registry.has(rig.bodies[0]));
    passes(Duration::from_secs(10)).await;
    assert!(!rig.rooms().registry.has(rig.bodies[0]));
    // All that was to be done with it is done, and who comes back finds what was there.
    rig.store.page(rig.bodies[0].page_id(), |page| {
        assert_eq!(page.projections.last().unwrap().at.seq.get(), 1);
        assert_eq!((page.snapshot_at.seq.get(), page.revisions.len()), (1, 1));
    });
    let ana = rig.open(0, 2).await?;
    assert_eq!(
        (opened(&rig, 0), ana.lines()),
        (2, vec!["Hello".to_owned()])
    );
    Ok(())
}

/// Somebody comes at the very moment at which the room goes. Whoever is let in is never in a room that
/// is not there.
#[tokio::test]
async fn whoever_comes_while_a_room_goes_finds_one() -> Result<()> {
    let policy = Policy {
        empty: ms(1),
        settle_after: ms(0),
        ..Policy::default()
    };
    let rig = Rig::with_policy(1, policy).await?;
    for round in 1..=1_000 {
        let mut tab = rig.open(0, round).await?;
        if round % 100 == 0 {
            tab.write("Hello").await?;
            tab.saved().await?;
        }
        drop(tab);
        // Around the moment at which it goes, a little earlier or later each time.
        for _ in 0..round % 7 {
            tokio::task::yield_now().await;
        }
        passes(ms(u64::from(round % 3))).await;
    }
    assert!(opened(&rig, 0) > 100, "it never went");
    assert_eq!(stored(&rig, 0), 10);
    Ok(())
}

#[tokio::test]
async fn a_room_with_something_unsaved_stays_though_everybody_has_left() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    rig.store.go_away(true);
    ana.write("typed and gone").await?;
    ana.listen(ms(10)).await?;
    drop(ana);
    passes(Duration::from_secs(24 * 3600)).await;
    assert!(rig.rooms().registry.has(rig.bodies[0]));
    rig.store.go_away(false);
    passes(Duration::from_secs(80)).await;
    assert!(!rig.rooms().registry.has(rig.bodies[0]));
    assert_eq!(stored(&rig, 0), 1);
    Ok(())
}

#[tokio::test]
async fn a_fault_in_a_room_ends_this_room_and_no_other() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mut ana = rig.open(0, 1).await?;
    let mut ben = rig.open(1, 2).await?;
    ana.write("saved").await?;
    ana.saved().await?;
    let plan = Plan::new(0, |_, _| panic!("a bug in a plan"));
    let answer = rig.edit(rig.bodies[0], UserId::generate(), plan).await;
    let expected = EditRefused::Ended(CloseReason::Restarting);
    assert_eq!(answer, Err(expected));
    assert_eq!(ana.end().await?, CloseReason::Restarting);
    ben.write("nothing happened").await?;
    ben.saved().await?;
    let again = rig.open(0, 3).await?;
    assert_eq!(again.lines(), ["saved"]);
    Ok(())
}

/// The room has a fault while its last save is on its way to the database. Whoever opened the page with what
/// was there before that would type into a document that nobody has.
#[tokio::test]
async fn a_page_is_opened_again_only_when_its_last_save_has_ended() -> Result<()> {
    for fate in [
        Fate::Slow(Duration::from_secs(9)),
        // Nobody hears of these any more, but they end.
        Fate::Hangs,
        Fate::Panics,
    ] {
        let rig = Rig::new(2).await?;
        let mut ana = rig.open(0, 1).await?;
        rig.store.decide(move |_| fate);
        ana.write("on its way").await?;
        ana.listen(ms(50)).await?;
        assert_eq!(rig.store.calls().len(), 1);
        let plan = Plan::new(0, |_, _| panic!("a bug in a plan"));
        let answer = rig.edit(rig.bodies[0], UserId::generate(), plan).await;
        assert!(answer.is_err());
        rig.store.decide(|_| Fate::Stored);
        // Another page has nothing to do with it.
        timeout(ms(500), rig.open(1, 2)).await??;
        let again = timeout(Duration::from_secs(60), rig.open(0, 3)).await??;
        let is_stored = matches!(fate, Fate::Slow(_));
        let expected: &[&str] = if is_stored { &["on its way"] } else { &[] };
        assert_eq!(again.lines(), expected, "{fate:?}");
        // For the database of the next one.
        tokio::time::resume();
    }
    Ok(())
}

#[tokio::test]
async fn pages_that_cannot_be_opened_say_why() -> Result<()> {
    let rig = Rig::new(4).await?;
    let id = |page: usize| rig.bodies[page].page_id();
    rig.store.page(id(0), |page| page.is_gone = true);
    rig.store.page(id(1), |page| {
        page.damage = Some(DamagedBody {
            generation: Generation::new(1),
            damage: Damage::Gap,
        });
    });
    // Nobody knows yet that this is not a document.
    rig.store
        .page(id(2), |page| page.snapshot = Some(vec![7, 7, 7].into()));
    for (page, why) in [
        (0, CloseReason::Gone),
        (1, CloseReason::Unreadable),
        (2, CloseReason::Unreadable),
    ] {
        let seat = rig.rooms().seat(rig.bodies[page], None).unwrap();
        assert_eq!(seat.opened().await, Err(why), "page {page}");
    }
    let damage = rig.store.page(id(2), |page| page.damage.unwrap().damage);
    assert_eq!(damage, Damage::Snapshot);

    rig.store.go_away(true);
    let seat = rig.rooms().seat(rig.bodies[3], None).unwrap();
    assert_eq!(seat.opened().await, Err(CloseReason::Restarting));
    // The next one asks again, whether the first has gone or not.
    rig.store.go_away(false);
    let next = rig.rooms().seat(rig.bodies[3], None).unwrap();
    assert_eq!(next.opened().await, Ok(Generation::new(1)));
    drop(seat);
    assert!(rig.rooms().registry.has(rig.bodies[3]));
    Ok(())
}

/// A new line at the top.
fn line(text: &str) -> Edit {
    Edit::Insert {
        parent: NodePath::ROOT,
        index: 0,
        nodes: write(&[paragraph(text)]).unwrap(),
    }
}

fn insert(text: &'static str) -> Plan {
    Plan::new(text.len(), move |_, _| Ok(vec![line(text)]))
}

/// The first of its edits can be made, and the second cannot. So the document is read again.
fn half_a_change() -> Plan {
    let nowhere = Edit::ReplaceText {
        text: [9, 9].into(),
        range: 0..0,
        runs: vec![TextRun::new("lost")],
    };
    Plan::new(0, move |_, _| Ok(vec![line("half"), nowhere]))
}

#[tokio::test]
async fn a_change_by_the_server_answers_when_it_is_stored() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    rig.store.decide(|_| Fate::Slow(ms(300)));
    let author = UserId::generate();
    let point = rig
        .edit(rig.bodies[0], author, insert("from outside"))
        .await;
    assert_eq!(point.unwrap(), point_of(&rig, 0).into());
    let written_by = rig.store.page(rig.bodies[0].page_id(), |page| {
        page.rows.values().next().unwrap().author
    });
    assert_eq!(written_by, Some(author));
    ana.until(|ana| ana.lines() == ["from outside"]).await?;

    // Refused, and nobody has seen anything of it.
    let refused = half_a_change();
    let answer = rig.edit(rig.bodies[0], author, refused).await;
    assert!(
        matches!(
            answer,
            Err(EditRefused::Refused(EditRefusal::NoSuchElement))
        ),
        "{answer:?}"
    );
    ana.write("still here").await?;
    ana.saved().await?;
    assert_eq!(ana.lines(), ["still here", "from outside"]);
    Ok(())
}

/// A change of the whole page takes a while, and somebody types all the time. What they type waits, and nothing of it is
/// lost, whether the change is made or takes too long.
#[tokio::test]
async fn what_is_typed_while_somebody_has_the_page_alone_comes_after_their_change() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let author = UserId::generate();
    let page = rig.collab.open(rig.bodies[0], author).await.unwrap();
    ana.write("one").await?;
    let time = TimeAlone::default();
    let memory = || page.memory_for(100);
    let alone = page.alone(memory().await.unwrap(), &time).await.unwrap();
    assert_eq!(stored(&rig, 0), 1, "what came before is not stored");
    let read = point_of(&rig, 0).into();
    ana.write("two").await?;
    ana.listen(ms(500)).await?;
    assert_eq!((stored(&rig, 0), ana.browser.unsettled()), (1, 1));
    let change = insert("all of it").only_on(read);
    page.edit_with(change, Way::Alone(alone)).await.unwrap();
    ana.saved().await?;
    let mut lines = ana.lines();
    lines.sort();
    assert_eq!(lines, ["all of it", "one", "two"]);

    // The next one takes too long. The others go on after what was left of five seconds, and there is no more of them.
    let alone = page.alone(memory().await.unwrap(), &time).await.unwrap();
    ana.write("three").await?;
    ana.listen(ms(4_400)).await?;
    assert_eq!((stored(&rig, 0), ana.browser.unsettled()), (3, 1));
    ana.listen(ms(200)).await?;
    assert_eq!((stored(&rig, 0), ana.browser.unsettled()), (4, 0));
    let late = page.edit_with(insert("late"), Way::Alone(alone)).await;
    assert_eq!(late, Err(EditRefused::Changed));
    let again = page.alone(memory().await.unwrap(), &time).await;
    assert!(matches!(again, Err(EditRefused::Busy)), "{again:?}");
    assert_eq!(ana.lines().len(), 4);
    Ok(())
}

/// A row that is there already, under the number that comes next.
#[tokio::test]
async fn when_the_log_is_not_what_the_room_thinks_nothing_is_lost() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let other = rig.next_server();
    let mut stranger = other.open(0, 9).await?;
    stranger.write("by another server").await?;
    stranger.saved().await?;
    ana.write("by Ana").await?;
    assert_eq!(ana.end().await?, CloseReason::Restarting);
    let ana = rig.join(0, ana.account, ana.browser).await?;
    let mut ana = ana;
    ana.saved().await?;
    let mut lines = ana.lines();
    lines.sort();
    assert_eq!(lines, ["by Ana", "by another server"]);
    Ok(())
}

/// The room reads its page again while the database is away. It takes nothing meanwhile, and loses nothing.
#[tokio::test]
async fn a_page_that_has_to_be_read_again_waits_for_the_database() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write("before").await?;
    ana.saved().await?;
    rig.store.go_away(true);
    let refused = half_a_change();
    let author = UserId::generate();
    assert!(rig.edit(rig.bodies[0], author, refused).await.is_err());
    ana.write("while it is away").await?;
    ana.listen(Duration::from_secs(60)).await?;
    assert_eq!((ana.browser.unsettled(), ana.closed), (1, None));
    rig.store.go_away(false);
    ana.saved().await?;
    assert_eq!(ana.lines(), ["while it is away", "before"]);
    let ben = rig.open(0, 2).await?;
    assert_eq!(ben.lines(), ana.lines());
    Ok(())
}

#[tokio::test]
async fn a_server_that_stops_saves_what_it_took_and_says_goodbye() -> Result<()> {
    let rig = Rig::new(20).await?;
    rig.store.decide(|_| Fate::Slow(ms(700)));
    let mut tabs = Vec::new();
    for page in 0..20 {
        let mut tab = rig.open(page, 1).await?;
        tab.write("the last words").await?;
        tabs.push(tab);
    }
    // They are with the rooms.
    passes(ms(1)).await;
    let before = tokio::time::Instant::now();
    rig.collab.stop().await;
    assert!(
        before.elapsed() < Duration::from_secs(3),
        "{:?}",
        before.elapsed()
    );
    for (page, tab) in tabs.iter_mut().enumerate() {
        assert_eq!(tab.end().await?, CloseReason::Stopping);
        assert_eq!((tab.browser.unsettled(), stored(&rig, page)), (0, 1));
    }
    let refused = rig.open(0, 2).await.err().map(|error| error.to_string());
    assert_eq!(refused.as_deref(), Some("no room: Stopping"));
    Ok(())
}

#[tokio::test]
async fn a_server_that_cannot_save_stops_all_the_same_and_confirms_nothing() -> Result<()> {
    let rig = Rig::new(2).await?;
    let mut ana = rig.open(0, 1).await?;
    rig.store.decide(|_| Fate::Hangs);
    ana.write("only here").await?;
    ana.listen(ms(10)).await?;
    // One that is still being opened.
    rig.store.door(At::Reads, Door::Shut);
    let opening = rig.rooms().seat(rig.bodies[1], None).unwrap();
    let before = tokio::time::Instant::now();
    rig.collab.stop().await;
    let took = before.elapsed();
    assert!((ms(6_000)..ms(6_600)).contains(&took), "{took:?}");
    assert_eq!(ana.end().await?, CloseReason::Stopping);
    assert_eq!((ana.browser.unsettled(), stored(&rig, 0)), (1, 0));
    assert_eq!(opening.opened().await, Err(CloseReason::Stopping));
    // The next server gets it from the browser.
    rig.store.door(At::Reads, Door::Open);
    rig.store.decide(|_| Fate::Stored);
    let next = rig.next_server();
    let mut ana = next.join(0, ana.account, ana.browser).await?;
    ana.saved().await?;
    assert_eq!(stored(&next, 0), 1);
    Ok(())
}

/// The document is read again, and those who have done nothing notice nothing.
#[tokio::test]
async fn whoever_breaks_a_page_goes_alone() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    let mut mallory = rig.open(0, 66).await?;
    let nonsense = OriginalUpdate::new(vec![9, 9, 9].into());
    mallory.send(ClientFrame::Update(nonsense).encode()).await?;
    assert_eq!(mallory.end().await?, CloseReason::Invalid);
    let refused =
        |message: &PageServerMessage| matches!(message, PageServerMessage::Refused { .. });
    assert!(mallory.browser.said.iter().any(refused));
    ana.write("Hello").await?;
    ana.saved().await?;
    assert_eq!(ana.closed, None);
    Ok(())
}

/// Somebody who is only on the way counts as well: the room waits for them.
#[tokio::test]
async fn a_place_keeps_a_room_open() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.reserve(0, UserId::generate(), Browser::new(1)?).await?;
    passes(Duration::from_secs(600)).await;
    assert!(rig.rooms().registry.has(rig.bodies[0]));
    let start = point_of(&rig, 0).into();
    ana.enter(Have::Through(start)).await?;
    ana.until(|ana| !ana.browser.said.is_empty()).await?;
    assert_eq!(opened(&rig, 0), 1);
    Ok(())
}

/// How many connections reading took at most, until all of this was done.
async fn most_readers<T>(rig: &Rig, work: impl Future<Output = T>) -> (T, usize) {
    let mut most = 0;
    let watching = async {
        loop {
            most = most.max(rig.store.there(At::Reads));
            passes(ms(1)).await;
        }
    };
    let done = tokio::select! {
        done = work => done,
        never = watching => never,
    };
    (done, most)
}

/// After a restart everybody comes back. The database has 20 connections, and others need some too.
#[tokio::test]
async fn six_pages_of_a_workspace_are_read_at_a_time() -> Result<()> {
    let rig = Rig::new(30).await?;
    rig.store.slow_down(ms(10));
    let coming = (0..30).map(|page| rig.rooms().seat(rig.bodies[page], None));
    let seats: Vec<_> = coming.map(Result::unwrap).collect();
    let opening = join_all(seats.iter().map(|seat| seat.opened()));
    let (opened, most) = most_readers(&rig, opening).await;
    assert!(opened.iter().all(Result::is_ok));
    assert_eq!(most, 6);
    Ok(())
}

/// Nobody waits for that, so it leaves the connections to others.
#[tokio::test]
async fn three_pages_are_settled_at_a_time() -> Result<()> {
    let rig = Rig::new(20).await?;
    let mut tabs = Vec::new();
    for page in 0..20 {
        tabs.push(rig.open(page, 1).await?);
    }
    for tab in &mut tabs {
        tab.write("to be settled").await?;
    }
    for tab in &mut tabs {
        tab.saved().await?;
    }
    rig.store.slow_down(ms(10));
    let settled = async {
        let is_projected = |page: usize| {
            let page = rig.bodies[page].page_id();
            rig.store.page(page, |page| !page.projections.is_empty())
        };
        while !(0..20).all(is_projected) {
            passes(ms(5)).await;
        }
    };
    let ((), most) = most_readers(&rig, settled).await;
    assert_eq!(most, 3);
    Ok(())
}

/// A right was taken away, and the first that the room hears of it is something that comes in after that.
#[tokio::test]
async fn a_frame_says_itself_what_its_author_may_do() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ben = rig.open(0, 1).await?;
    ben.write("allowed").await?;
    ben.saved().await?;
    ben.browser.type_line("too late")?;
    for frame in ben.browser.unsent() {
        ben.send_as(AccessLevel::View, frame).await?;
    }
    ben.until(|ben| refusal(ben).is_some()).await?;
    assert_eq!(refusal(&ben), Some(Refused::NotAllowed));
    assert_eq!((stored(&rig, 0), ben.closed), (1, None));
    Ok(())
}
