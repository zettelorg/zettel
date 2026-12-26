//! What pages take in memory, who makes way when there is not enough, and who is refused then.

use std::time::Duration;

use anyhow::Result;
use tokio::time::{Instant, timeout};
use zettel_api::{EditRefusal, UserId};
use zettel_collab::CloseReason;
use zettel_test_support::Browser;

use super::limits::refusal;
use super::rig::{Rig, Tab, ms, stored};
use super::store::Fate;
use crate::Memory;
use crate::collab::memory::{Ledger, Owner, Payer, Purpose};

const MIB: usize = 1 << 20;
/// Then 128 MiB are for open pages, 16 of these for what is written, and 25 for what is on its way.
pub(super) const SMALL: Memory = Memory::from_mib(427);

pub(super) fn open(rig: &Rig) -> &Ledger {
    &rig.rooms().pools.open
}

pub(super) fn moving(rig: &Rig) -> &Ledger {
    &rig.rooms().pools.moving
}

/// So many lines of one letter take 4 MiB.
pub(super) const LINES: usize = 3_000;

/// Pastes 4 MiB into a page, or as many times that.
pub(super) async fn fill(tab: &mut Tab, times: usize) -> Result<()> {
    for _ in 0..times {
        tab.browser.paste(&["x"; LINES])?;
        tab.send_all().await?;
    }
    tab.saved().await
}

pub(super) fn why(error: Option<anyhow::Error>) -> String {
    error.map(|error| error.to_string()).unwrap_or_default()
}

/// She goes through her large pages, one after the other, and has only one of them open at a time.
#[tokio::test]
async fn nobody_waits_for_pages_that_nobody_has_open() -> Result<()> {
    let rig = Rig::with_memory(12, SMALL).await?;
    let ana = UserId::generate();
    for page in 0..12 {
        let mut tab = rig.join(page, ana, Browser::new(1)?).await?;
        fill(&mut tab, 2).await?;
        drop(tab);
        tokio::time::sleep(ms(2)).await;
    }
    for page in 0..12 {
        let before = Instant::now();
        let tab = rig.join(page, ana, Browser::new(2)?).await?;
        assert_eq!(tab.lines().len(), 2 * LINES);
        assert!(before.elapsed() < ms(300), "{:?}", before.elapsed());
        drop(tab);
        tokio::time::sleep(ms(2)).await;
    }
    let there = (0..12).filter(|page| rig.rooms().registry.has(rig.bodies[*page]));
    let there: Vec<_> = there.collect();
    // The oldest ones have gone, and no more than had to.
    assert!((2..=5).contains(&there.len()), "{there:?}");
    assert_eq!(there.last(), Some(&11));
    assert!(there.is_sorted_by(|one, next| next - one == 1), "{there:?}");
    Ok(())
}

/// Others have opened page after page, and left. Theirs go after hers, and nobody is refused.
#[tokio::test]
async fn what_others_have_left_open_closes_the_server_to_nobody() -> Result<()> {
    let rig = Rig::with_memory(14, SMALL).await?;
    let ana = UserId::generate();
    let mut hers = rig.join(0, ana, Browser::new(1)?).await?;
    fill(&mut hers, 1).await?;
    drop(hers);
    for page in 1..12 {
        let mut tab = rig.open(page, 1).await?;
        fill(&mut tab, 2).await?;
        drop(tab);
        tokio::time::sleep(ms(2)).await;
    }
    let is_there = |page: &usize| rig.rooms().registry.has(rig.bodies[*page]);
    let gone: Vec<_> = (0..12).filter(|page| !is_there(page)).collect();
    assert_eq!(gone, [0, 1], "the oldest have made way");
    let mut next = rig.join(12, ana, Browser::new(1)?).await?;
    fill(&mut next, 2).await?;
    let mut ben = rig.open(13, 1).await?;
    fill(&mut ben, 2).await?;
    Ok(())
}

/// Somebody opens empty pages and pastes into them, as much as they can.
#[tokio::test]
async fn whoever_pastes_too_much_is_stopped_and_others_open_and_write_as_always() -> Result<()> {
    let rig = Rig::with_memory(16, SMALL).await?;
    let mallory = UserId::generate();
    let ana = UserId::generate();
    let mut hers = rig.join(15, ana, Browser::new(1)?).await?;
    let mut tabs = Vec::new();
    let mut refused = None;
    for page in 0..14 {
        let mut tab = match rig.join(page, mallory, Browser::new(1)?).await {
            Ok(tab) => tab,
            Err(error) => {
                refused = Some(error);
                break;
            }
        };
        if let Err(error) = fill(&mut tab, 2).await {
            refused = Some(error);
            break;
        }
        tabs.push(tab);
    }
    assert!(why(refused).contains("TooMuchOpen"));
    let (all, his) = (
        open(&rig).taken(Owner::All),
        open(&rig).taken(Owner::Account(mallory)),
    );
    assert!((30 * MIB..70 * MIB).contains(&his), "{his}");
    assert!(all < 128 * MIB);
    hers.write("typed as always").await?;
    hers.saved().await?;
    fill(&mut hers, 2).await?;
    let mut ben = rig.open(14, 1).await?;
    fill(&mut ben, 1).await?;
    // It is his again once he has closed something.
    tabs.truncate(1);
    rig.join(13, mallory, Browser::new(2)?).await.map(drop)
}

/// The same with pages that were all opened while they were empty. It is the pasting that is stopped, and not only
/// what comes after it.
#[tokio::test]
async fn pages_that_are_open_grow_no_further_than_there_is_memory() -> Result<()> {
    let rig = Rig::with_memory(12, SMALL).await?;
    let mallory = UserId::generate();
    let mut tabs = Vec::new();
    for page in 0..12 {
        tabs.push(rig.join(page, mallory, Browser::new(1)?).await?);
    }
    let mut refused = None;
    for tab in &mut tabs {
        if let Err(error) = fill(tab, 2).await {
            refused = Some(error);
            break;
        }
    }
    assert_eq!(why(refused), "there is no room for it: TooMuchOpen");
    let his = open(&rig).taken(Owner::Account(mallory));
    assert!((30 * MIB..60 * MIB).contains(&his), "{his}");
    Ok(())
}

/// Ana's own pages are empty, and somebody else fills them.
#[tokio::test]
async fn what_somebody_writes_counts_for_them_and_not_for_who_opened_the_page() -> Result<()> {
    let rig = Rig::with_memory(5, SMALL).await?;
    let (ana, mallory) = (UserId::generate(), UserId::generate());
    let mut hers = Vec::new();
    let mut his = Vec::new();
    for page in 0..3 {
        hers.push(rig.join(page, ana, Browser::new(1)?).await?);
        let mut tab = rig.join(page, mallory, Browser::new(2)?).await?;
        fill(&mut tab, 2).await?;
        his.push(tab);
    }
    let of = |who| open(&rig).taken(Owner::Account(who));
    assert!(of(ana) < 2 * MIB, "{}", of(ana));
    assert!(of(mallory) > 20 * MIB, "{}", of(mallory));
    rig.join(4, ana, Browser::new(1)?).await?;
    // What the pages had when they were opened counts for whoever stays, and what he wrote stays with him.
    drop(hers);
    tokio::time::sleep(ms(1)).await;
    let rooms = 4 * 48 * 1024;
    assert!(of(ana) < rooms, "{}", of(ana));
    drop(his);
    let _ana = rig.join(0, ana, Browser::new(3)?).await?;
    assert!(of(mallory) > 20 * MIB, "{}", of(mallory));
    Ok(())
}

/// Larger than that, nothing could be made from it any more.
#[tokio::test]
async fn a_page_grows_up_to_a_size_and_then_only_gets_smaller() -> Result<()> {
    let rig = Rig::with_memory(1, SMALL).await?;
    let most = rig.rooms().pools.most_of_page();
    let (mut ana, mut ben) = (rig.open(0, 1).await?, rig.open(0, 2).await?);
    let full = loop {
        ana.browser.paste(&["x"; 1_000])?;
        ana.send_all().await?;
        let settled = |tab: &Tab| tab.closed.is_some() || tab.browser.unsettled() == 0;
        ana.until(settled).await?;
        if ana.closed.is_some() {
            break refusal(&ana);
        }
    };
    assert_eq!(full, Some(EditRefusal::DocumentFull));
    assert_eq!(ana.closed, Some(CloseReason::TooLarge));
    let takes = open(&rig).taken(Owner::All);
    assert!(takes > most * 3 / 4 && takes <= most + MIB, "{takes}");
    let lines = ben.lines().len();
    ben.until(|ben| ben.lines().len() >= lines).await?;
    ben.listen(ms(100)).await?;
    ben.browser.clear()?;
    ben.send_all().await?;
    ben.saved().await?;
    // Once it is settled it is known how little is left.
    ben.listen(Duration::from_secs(3)).await?;
    let takes = open(&rig).taken(Owner::All);
    assert!(takes < most / 2, "{takes}");
    ben.write("there is room again").await?;
    ben.saved().await
}

/// She has just left, and what she typed is not saved yet. Her page goes when it is.
#[tokio::test]
async fn a_page_that_has_to_go_saves_what_it_has() -> Result<()> {
    let rig = Rig::with_memory(6, SMALL).await?;
    let ana = UserId::generate();
    for page in 0..3 {
        let mut tab = rig.join(page, ana, Browser::new(1)?).await?;
        fill(&mut tab, 2).await?;
    }
    rig.store.decide(|_| Fate::Slow(ms(800)));
    let mut last = rig.join(0, ana, Browser::new(2)?).await?;
    last.write("just before she left").await?;
    last.listen(ms(5)).await?;
    drop(last);
    let before = Instant::now();
    // It needs all of them.
    let needs = 80 * MIB;
    let payer = Payer {
        workspace: rig.bodies[0].workspace_id(),
        account: Some(ana),
    };
    let load = rig.rooms().claim(payer, Purpose::Have, needs).await;
    assert!(load.is_ok(), "{load:?}");
    let waited = before.elapsed();
    assert!((ms(500)..ms(2_000)).contains(&waited), "{waited:?}");
    assert_eq!(stored(&rig, 0), 3);
    drop(load);
    let again = rig.open(0, 3).await?;
    assert_eq!(again.lines()[0], "just before she left");
    Ok(())
}

/// Nothing was made of its last version when the room had to go, so somebody else does that.
#[tokio::test]
async fn what_is_made_of_a_page_is_made_though_it_had_to_go() -> Result<()> {
    use zettel_db::body::{Behind, Needs};

    let rig = Rig::with_memory(2, SMALL).await?;
    let ana = UserId::generate();
    // What it does when it starts is over.
    tokio::time::sleep(ms(10)).await;
    let mut tab = rig.join(0, ana, Browser::new(1)?).await?;
    tab.write("quickly").await?;
    tab.saved().await?;
    drop(tab);
    let body = rig.bodies[0];
    let needs = Needs::Settling;
    rig.store.owe(vec![Behind { body, needs }]);
    let projected = || {
        rig.store
            .page(body.page_id(), |page| page.projections.len())
    };
    let room = rig.rooms().registry.empty(Payer {
        workspace: body.workspace_id(),
        account: None,
    });
    rig.rooms().registry.send_away(&room[0].who);
    drop(room);
    tokio::time::sleep(ms(10)).await;
    assert!(!rig.rooms().registry.has(body));
    assert_eq!(projected(), 0);
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(projected(), 1);
    Ok(())
}

/// Somebody comes at the moment at which it was told to go.
#[tokio::test]
async fn a_page_that_has_to_go_stays_if_somebody_comes() -> Result<()> {
    let rig = Rig::with_memory(1, SMALL).await?;
    let mut ana = rig.open(0, 1).await?;
    rig.store.decide(|_| Fate::Slow(ms(500)));
    ana.write("unsaved").await?;
    ana.listen(ms(5)).await?;
    drop(ana);
    let payer = Payer {
        workspace: rig.bodies[0].workspace_id(),
        account: None,
    };
    let room = rig.rooms().registry.empty(payer);
    rig.rooms().registry.send_away(&room[0].who);
    let mut ben = rig.open(0, 2).await?;
    ben.write("he stays").await?;
    ben.saved().await?;
    ben.listen(Duration::from_secs(5)).await?;
    assert_eq!(ben.closed, None);
    assert_eq!(
        rig.store.page(rig.bodies[0].page_id(), |page| page.opened),
        1
    );
    // Nobody needs its memory any more, so it is there for a while after him, as any other.
    drop(ben);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(rig.rooms().registry.has(rig.bodies[0]));
    Ok(())
}

/// Nothing can be saved, and somebody goes on sending. Others can still type.
#[tokio::test]
async fn what_waits_to_be_saved_leaves_room_for_others() -> Result<()> {
    let rig = Rig::with_memory(8, SMALL).await?;
    let mallory = UserId::generate();
    let mut ana = rig.open(7, 9).await?;
    rig.store.decide(|_| Fate::Hangs);
    let mut tabs = Vec::new();
    let mut refused = None;
    for page in 0..7 {
        let mut tab = rig.join(page, mallory, Browser::new(1)?).await?;
        if let Err(error) = tab.write(&"x".repeat(4 * MIB)).await {
            refused = Some(error);
        }
        tabs.push(tab);
    }
    assert_eq!(why(refused), "there is no room for it: Busy");
    let his = moving(&rig).taken(Owner::Account(mallory));
    assert!((7 * MIB..13 * MIB).contains(&his), "{his}");
    ana.write(&"x".repeat(2 * MIB)).await?;
    rig.store.decide(|_| Fate::Stored);
    ana.saved().await?;
    tabs[0].saved().await?;
    // Only what he has not read is left.
    let is_saved = async {
        while moving(&rig).taken(Owner::Account(mallory)) > 1_000 {
            tokio::time::sleep(ms(1)).await;
        }
    };
    timeout(Duration::from_secs(10), is_saved).await?;
    // Whoever is refused comes back with what they have.
    let last = tabs.pop().unwrap();
    let mut last = rig.join(6, mallory, last.browser).await?;
    last.saved().await
}

/// He has stopped reading, and what waits for him is in the memory of the server.
#[tokio::test]
async fn what_waits_for_whoever_reads_slowly_is_counted() -> Result<()> {
    let rig = Rig::with_memory(1, SMALL).await?;
    let mut ana = rig.open(0, 1).await?;
    let ben = rig.open(0, 2).await?;
    let _cleo = rig.open(0, 3).await?;
    for _ in 0..3 {
        ana.write(&"x".repeat(300_000)).await?;
        ana.saved().await?;
    }
    tokio::time::sleep(ms(200)).await;
    let his = moving(&rig).taken(Owner::Account(ben.account));
    let all = moving(&rig).taken(Owner::All);
    assert!((900_000..950_000).contains(&his), "{his}");
    // Everybody waits for the same bytes, so they are there once.
    assert!((900_000..950_000).contains(&all), "{all}");
    drop(ben);
    tokio::time::sleep(ms(200)).await;
    assert!(moving(&rig).taken(Owner::All) > 900_000);
    Ok(())
}

/// Everything that rooms take is counted, and comes back when they go.
#[tokio::test]
async fn what_rooms_take_is_counted_and_comes_back() -> Result<()> {
    let rig = Rig::new(20).await?;
    let mut tabs = Vec::new();
    for page in 0..20 {
        let mut tab = rig.open(page, 1).await?;
        tab.write(&"x".repeat(100_000)).await?;
        tab.saved().await?;
        tabs.push(tab);
    }
    let of_one = || open(&rig).taken(Owner::Account(tabs[0].account));
    // The document, and the entries for whoever catches up.
    let before = of_one();
    assert!((200_000..300_000).contains(&before), "{before}");
    assert!(open(&rig).taken(Owner::All) >= 20 * 200_000);
    // Cursors are not in the document, though they come all day long.
    for clock in 1..=200 {
        let cursor = tabs[0].browser.move_cursor(clock, &"x".repeat(900))?;
        tabs[0].send(cursor).await?;
    }
    tokio::time::sleep(Duration::from_secs(20)).await;
    let now = open(&rig).taken(Owner::Account(tabs[0].account));
    assert!(now <= before + 5_000, "{now} instead of {before}");
    drop(tabs);
    tokio::time::sleep(Duration::from_secs(120)).await;
    let taken = [open(&rig), moving(&rig)].map(|ledger| ledger.taken(Owner::All));
    assert_eq!(taken, [0, 0]);
    Ok(())
}

/// The same for a program that writes through the API.
#[tokio::test]
async fn a_change_by_the_server_has_the_same_limit() -> Result<()> {
    use zettel_collab::{EditRefused, Plan};
    use zettel_doc::engine::EditRefusal;

    let rig = Rig::with_memory(1, SMALL).await?;
    let mut ana = rig.open(0, 1).await?;
    fill(&mut ana, 1).await?;
    let max = rig.rooms().pools.most_of_page();
    let large = Plan::new(max, |_, _| Ok(Vec::new()));
    let answer = rig.edit(rig.bodies[0], ana.account, large).await;
    let why = EditRefusal::DocumentTooLarge { max };
    assert_eq!(answer, Err(EditRefused::Refused(why)));
    let small = Plan::new(100, |_, _| Ok(Vec::new()));
    let answer = rig.edit(rig.bodies[0], ana.account, small).await;
    assert!(answer.is_ok(), "{answer:?}");
    Ok(())
}

/// One after the other takes what is left, and stays. Whoever comes after them finds as much as they have all the
/// same, and nobody loses a letter.
#[tokio::test]
async fn whoever_has_far_more_than_others_loses_a_page_to_them() -> Result<()> {
    let rig = Rig::with_memory(20, SMALL).await?;
    let mut greedy = Vec::new();
    for account in 0..6 {
        let mallory = UserId::generate();
        for number in 0..3 {
            let page = account * 3 + number;
            let Ok(mut tab) = rig.join(page, mallory, Browser::new(1)?).await else {
                break;
            };
            // It may be refused, or lose this page to the next one.
            let _ = fill(&mut tab, 3).await;
            greedy.push((page, tab));
        }
    }
    let mut ana = rig.open(18, 1).await?;
    fill(&mut ana, 1).await?;
    ana.write("as always").await?;
    ana.saved().await?;
    let mut closed = 0;
    for (page, tab) in &mut greedy {
        tab.listen(ms(50)).await?;
        if let Some(why) = tab.closed {
            assert_eq!(why, CloseReason::TooMuchOpen);
            closed += 1;
            // What was confirmed is there.
            let lines = tab.lines().len() - tab.browser.unsettled() * LINES;
            assert_eq!(stored(&rig, *page) * LINES, lines);
        }
    }
    assert!(closed > 0, "nobody has made way");
    assert!(open(&rig).taken(Owner::All) < 129 * MIB);
    Ok(())
}

/// What fills the server is on its way into rooms that are still being opened, so nobody can be closed for it. Then it
/// is in vain to close those who have next to nothing, and somebody new waits a moment.
#[tokio::test]
async fn nobody_with_a_small_page_is_closed_for_somebody_new() -> Result<()> {
    let rig = Rig::with_memory(9, SMALL).await?;
    let mut small = Vec::new();
    for page in 0..8 {
        let mut tab = rig.open(page, 1).await?;
        tab.write(&"x".repeat(100_000)).await?;
        tab.saved().await?;
        small.push(tab);
    }
    let workspace = rig.bodies[0].workspace_id();
    // Of 128 MiB, an eighth is for what is written, and of the rest a workspace gets three quarters: 84. So there is
    // too little, and it would be enough if three of the small pages went.
    let left = 84 * MIB + 500_000 - open(&rig).taken(Owner::All);
    let mut opening = Vec::new();
    for _ in 0..40 {
        let payer = Payer {
            workspace,
            account: Some(UserId::generate()),
        };
        opening.push(open(&rig).weigh(payer.owners(Purpose::Have), left / 40));
    }
    let coming = rig.open(8, 1);
    let relief = async {
        tokio::time::sleep(ms(1_000)).await;
        opening.clear();
    };
    let (ana, ()) = tokio::join!(coming, relief);
    ana?.write("there after all").await?;
    for tab in &mut small {
        tab.write("as always").await?;
        tab.saved().await?;
        assert_eq!(tab.closed, None);
    }
    Ok(())
}
