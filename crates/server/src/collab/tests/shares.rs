//! Whose a page is that many have open, whose page goes when there is no room, and what each of them is told.

use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use anyhow::{Context as _, Result};
use futures_util::future::join_all;
use zettel_api::UserId;
use zettel_collab::CloseReason;
use zettel_test_support::Browser;

use super::memory::{LINES, SMALL, fill, moving, open, why};
use super::rig::{Rig, Tab, everything, ms};
use crate::collab::memory::{FOR_SAVES, Load, Owner, Payer, Purpose};
use crate::collab::registry::Handle;
use crate::{Lane, Memory};

const MIB: usize = 1 << 20;
/// Of the 128 MiB of [`SMALL`], one workspace gets so much, without what is only for writing.
const FULL: usize = 84 * MIB;

fn payer(rig: &Rig, account: UserId) -> Payer {
    Payer {
        workspace: rig.bodies[0].workspace_id(),
        account: Some(account),
    }
}

/// Pages that are stored and that nobody has open. So what they take counts for those who open them.
async fn store(rig: &Rig, pages: impl IntoIterator<Item = usize>, times: usize) -> Result<()> {
    for page in pages {
        let mut tab = rig.open(page, 1).await?;
        fill(&mut tab, times).await?;
        drop(tab);
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert!(!rig.rooms().registry.has(rig.bodies[page]));
    }
    Ok(())
}

/// Somebody with this much who cannot lose a page, as if it were on its way into one. Then `left` is left.
async fn all_but(rig: &Rig, left: usize) -> Load {
    // What is kept for a moment only is gone after this.
    tokio::time::sleep(Duration::from_secs(10)).await;
    let taken = open(rig).taken(Owner::All);
    let owners = payer(rig, UserId::generate()).owners(Purpose::Have);
    open(rig).weigh(owners, FULL - left - taken)
}

/// So many people who have a little each, which makes an even share small.
fn crowd(rig: &Rig, people: usize) -> Vec<Load> {
    let somebody = |_| payer(rig, UserId::generate()).owners(Purpose::Have);
    let people = (0..people).map(somebody);
    people.map(|who| open(rig).weigh(who, MIB)).collect()
}

fn room(rig: &Rig, page: usize) -> Option<Arc<Handle>> {
    let rooms = rig
        .rooms()
        .registry
        .occupied(payer(rig, UserId::generate()));
    let mut rooms = rooms.into_iter().map(|page| page.who);
    rooms.find(|room| room.body == rig.bodies[page])
}

/// Of these pages, those that are open and stay so.
fn still_open(rig: &Rig, pages: usize) -> Vec<usize> {
    let stays = |page: &usize| room(rig, *page).is_some_and(|room| room.closed_for().is_none());
    (0..pages).filter(stays).collect()
}

/// Everybody who can do something does it.
async fn a_while() {
    for _ in 0..1_000 {
        tokio::task::yield_now().await;
    }
}

/// Two people come at once, and one page is enough for both. Its document is large, so it takes a moment until its
/// memory is free, and meanwhile the room is not open any more.
#[tokio::test]
async fn one_page_goes_for_two_who_wait_though_it_takes_a_moment() -> Result<()> {
    let rig = Rig::with_memory(6, SMALL).await?;
    store(&rig, 0..5, 3).await?;
    let mut tabs = Vec::new();
    for page in 0..5 {
        tabs.push(rig.open(page, 2).await?);
    }
    let _others = all_but(&rig, MIB).await;
    // Nothing is freed while every place on the processor is taken.
    let (finish, finished) = sync_channel::<()>(0);
    let finished = Arc::new(std::sync::Mutex::new(finished));
    let cpu = rig.collab.cpu().clone();
    let busy = join_all((0..4).map(|_| {
        let finished = Arc::clone(&finished);
        cpu.run(Lane::Interactive, move || finished.lock().unwrap().recv())
    }));
    let come = || {
        let payer = payer(&rig, UserId::generate());
        rig.rooms().claim(payer, Purpose::Have, 3 * MIB)
    };
    let story = async {
        let (first, second) = (come(), come());
        let story = async {
            a_while().await;
            assert_eq!(still_open(&rig, 5).len(), 4);
            // Something small is given back, and both look again.
            drop(open(&rig).weigh(vec![Owner::All], 1));
            a_while().await;
            assert_eq!(still_open(&rig, 5).len(), 4, "another one for the same");
            drop(finish);
        };
        tokio::join!(first, second, story)
    };
    let ((first, second, ()), _) = tokio::join!(story, busy);
    assert!(first.is_ok() && second.is_ok());
    assert_eq!(still_open(&rig, 5).len(), 4);
    Ok(())
}

/// It is the largest page of all, and ten people have it open. One person alone has less, and far more for herself.
#[tokio::test]
async fn the_page_of_a_team_stays_and_opens_when_others_have_more_for_themselves() -> Result<()> {
    let rig = Rig::with_memory(4, SMALL).await?;
    store(&rig, [0], 3).await?;
    store(&rig, 1..4, 2).await?;
    let team: Vec<_> = (0..10).map(|_| UserId::generate()).collect();
    let come = async |client: u32| {
        let coming = team
            .iter()
            .zip(client..)
            .map(async |(who, client)| rig.join(0, *who, Browser::new(client)?).await);
        join_all(coming)
            .await
            .into_iter()
            .collect::<Result<Vec<_>>>()
    };
    let mut there = come(10).await?;
    let of = |who| open(&rig).taken(Owner::Account(who));
    assert!((MIB..2 * MIB).contains(&of(team[0])), "{}", of(team[0]));
    let mut alone = Vec::new();
    for page in 1..4 {
        alone.push(rig.open(page, 2).await?);
    }
    let others = all_but(&rig, 0).await;
    let new = rig.rooms();
    let new = new.claim(payer(&rig, UserId::generate()), Purpose::Have, 3 * MIB);
    let new = new.await;
    assert!(new.is_ok());
    let open_now = still_open(&rig, 4);
    assert!(open_now.contains(&0) && open_now.len() == 3, "{open_now:?}");
    there[9].write("nobody has noticed").await?;
    there[9].saved().await?;

    // They all leave, and the server is full when they come back.
    drop((new, there, others));
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert!(!rig.rooms().registry.has(rig.bodies[0]));
    let _others = all_but(&rig, 0).await;
    let there = come(30).await?;
    assert_eq!(there[0].lines().len(), 3 * LINES + 1);
    Ok(())
}

/// Coming and going changes the parts, and nobody ever has more of a page than if they had opened it alone.
#[tokio::test]
async fn nobody_gets_small_on_pages_of_others_or_makes_others_large() -> Result<()> {
    let rig = Rig::with_memory(2, SMALL).await?;
    store(&rig, 0..2, 2).await?;
    let (ana, mallory) = (UserId::generate(), UserId::generate());
    let of = |who| open(&rig).taken(Owner::Account(who));
    let hers = rig.join(0, ana, Browser::new(2)?).await?;
    let alone = of(ana);
    assert!(alone > 7 * MIB, "{alone}");
    let his = rig.join(1, mallory, Browser::new(3)?).await?;
    let before = of(mallory);
    let there = rig.join(0, mallory, Browser::new(4)?).await?;
    // Two tabs of one person are one person.
    let again = rig.join(0, mallory, Browser::new(5)?).await?;
    tokio::time::sleep(ms(1)).await;
    assert!(of(mallory) >= before + alone / 2 - MIB, "he got smaller");
    assert!(of(ana).abs_diff(alone / 2) < MIB, "{} of {alone}", of(ana));
    let all = open(&rig).taken(Owner::All);
    assert!((of(ana) + of(mallory)).abs_diff(all) <= 2);
    drop((there, again));
    tokio::time::sleep(ms(1)).await;
    assert!(of(ana).abs_diff(alone) < MIB, "{} of {alone}", of(ana));
    assert!(of(mallory).abs_diff(before) < MIB);
    // When nobody is there, it still is whose it was.
    drop((hers, his));
    tokio::time::sleep(ms(1)).await;
    assert!(of(ana) > 7 * MIB && of(mallory) > 7 * MIB);
    Ok(())
}

/// Mallory opens one page after the other and does not wait for any of them. What counted for nobody would have no
/// limit, and the others would seem to be those who have most.
#[tokio::test]
async fn whoever_leaves_before_the_page_is_there_has_it_all_the_same() -> Result<()> {
    let rig = Rig::with_memory(2, SMALL).await?;
    store(&rig, 0..2, 1).await?;
    let mallory = UserId::generate();
    let come_and_go = async |page: usize| {
        let seat = rig.rooms().seat(rig.bodies[page], Some(mallory));
        drop(seat.unwrap());
        tokio::time::sleep(Duration::from_secs(1)).await;
        rig.rooms().registry.has(rig.bodies[page])
    };
    assert!(come_and_go(0).await);
    let his = open(&rig).taken(Owner::Account(mallory));
    assert!(his > 3 * MIB, "{his}");
    assert_eq!(his, open(&rig).taken(Owner::All));
    // As much as he may have.
    let _more = open(&rig).weigh(payer(&rig, mallory).owners(Purpose::Have), 48 * MIB);
    assert!(!come_and_go(1).await);
    Ok(())
}

/// Mallory has more than Ana, and all of it is for a page that is still being loaded.
#[tokio::test]
async fn a_page_that_is_loading_goes_before_a_smaller_one_that_is_open() -> Result<()> {
    let rig = Rig::with_memory(2, SMALL).await?;
    store(&rig, [0], 1).await?;
    let mut tab = rig.open(1, 1).await?;
    tab.write(&"x".repeat(5 * MIB)).await?;
    tab.saved().await?;
    drop(tab);
    tokio::time::sleep(Duration::from_secs(120)).await;
    let _hers = rig.open(0, 2).await?;
    let _crowd = crowd(&rig, 16);
    let expected = 5 * MIB * crate::collab::USUALLY;
    let _others = all_but(&rig, expected + MIB).await;
    rig.store.slow_down(Duration::from_secs(2));
    let mallory = UserId::generate();
    let _his = rig.rooms().seat(rig.bodies[1], Some(mallory)).unwrap();
    // Its size is known, and what is in it is not.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let his = open(&rig).taken(Owner::Account(mallory));
    assert!(his >= expected, "{his}");
    let new = payer(&rig, UserId::generate());
    let claimed = rig.rooms().claim(new, Purpose::Have, 2 * MIB).await;
    assert!(claimed.is_ok());
    assert_eq!(still_open(&rig, 2), [0]);
    Ok(())
}

/// Ana has more than anybody. She gets no more by asking for little at a time, neither to have it nor to write.
#[tokio::test]
async fn whoever_has_most_takes_no_page_from_others() -> Result<()> {
    let rig = Rig::with_memory(4, SMALL).await?;
    store(&rig, 0..2, 1).await?;
    store(&rig, 2..4, 2).await?;
    let ana = UserId::generate();
    let _hers = [
        rig.join(0, ana, Browser::new(2)?).await?,
        rig.join(1, ana, Browser::new(2)?).await?,
    ];
    let mut others = Vec::new();
    for page in 2..4 {
        others.push(rig.open(page, 2).await?);
    }
    // An even share is so small among all these that only what she has herself keeps the pages of others open.
    let _crowd = crowd(&rig, 8);
    let claim = async |purpose| {
        let claimed = rig.rooms().claim(payer(&rig, ana), purpose, MIB).await;
        claimed.err()
    };
    let small = all_but(&rig, 6 * MIB).await;
    assert!(claim(Purpose::Have).await.is_some());
    assert_eq!(still_open(&rig, 4).len(), 4);
    drop(small);
    // Now the part for writers is used up as well.
    let _writers = open(&rig).weigh(
        payer(&rig, UserId::generate()).owners(Purpose::Write),
        96 * MIB - open(&rig).taken(Owner::All),
    );
    assert!(claim(Purpose::Write).await.is_some());
    assert_eq!(still_open(&rig, 4).len(), 4);
    Ok(())
}

/// Lines of one letter take much more than the bytes that are stored say, which only the reading shows.
#[tokio::test]
async fn a_page_that_is_larger_than_expected_waits_for_its_memory() -> Result<()> {
    let rig = Rig::with_memory(1, SMALL).await?;
    store(&rig, [0], 2).await?;
    let stored = rig.store.page(rig.bodies[0].page_id(), |page| {
        crate::collab::stored_bytes(&page.content())
    });
    let expected = stored * crate::collab::USUALLY;
    assert!(expected < 6 * MIB, "{expected}");
    let others = all_but(&rig, 7 * MIB).await;
    let coming = rig.open(0, 2);
    let relief = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(open(&rig).taken(Owner::All) <= FULL);
        // It was read once, and is read again when there is enough.
        let opened = rig.store.page(rig.bodies[0].page_id(), |page| page.opened);
        assert_eq!(opened, 2);
        drop(others);
    };
    let (tab, ()) = tokio::join!(coming, relief);
    assert_eq!(tab?.lines().len(), 2 * LINES);
    Ok(())
}

/// A machine on which no page may take more than some 12 MiB, or 3 MiB to be sent.
const TINY: Memory = Memory::from_mib(64);

/// A server that has moved to a smaller machine. Trying again would never help.
#[tokio::test]
async fn a_page_that_would_not_fit_an_empty_server_says_so_at_once() -> Result<()> {
    let rig = Rig::new(1).await?;
    store(&rig, [0], 4).await?;
    let rig = rig.next_server_with(TINY);
    let before = tokio::time::Instant::now();
    let refused = why(rig.open(0, 2).await.err());
    assert_eq!(refused, "the room is over: TooLargeHere");
    assert!(before.elapsed() < ms(100), "{:?}", before.elapsed());
    Ok(())
}

/// Its long lines look too large by the bytes.
#[tokio::test]
async fn a_page_that_only_looks_too_large_opens() -> Result<()> {
    let rig = Rig::with_memory(1, Memory::from_mib(256)).await?;
    let mut ben = rig.open(0, 1).await?;
    ben.write(&"x".repeat(7 * MIB)).await?;
    ben.saved().await?;
    drop(ben);
    tokio::time::sleep(Duration::from_secs(120)).await;
    let ben = rig.open(0, 2).await?;
    assert_eq!(ben.lines()[0].len(), 7 * MIB);
    Ok(())
}

/// Somebody has written a lot and deleted it, and then the server was killed. The log says how much it was, and not
/// that nothing of it is left.
#[tokio::test]
async fn a_page_of_which_most_was_deleted_is_not_too_large() -> Result<()> {
    let rig = Rig::new(3).await?;
    let mut many = rig.open(0, 1).await?;
    fill(&mut many, 4).await?;
    let mut long = rig.open(1, 1).await?;
    long.write(&"x".repeat(4 * MIB)).await?;
    let mut unknown = rig.open(2, 1).await?;
    fill(&mut unknown, 4).await?;
    for tab in [&mut many, &mut long, &mut unknown] {
        tab.browser.clear()?;
        tab.send_all().await?;
        tab.saved().await?;
    }
    let rig = rig.next_server_with(TINY);
    for page in 0..2 {
        let tab = rig.open(page, 2).await?;
        assert_eq!(tab.lines().concat(), "");
        let room = room(&rig, page).context("no room")?;
        assert!(room.bytes() < MIB, "{}", room.bytes());
    }
    // As long as nobody knows, it is worth trying again.
    rig.store.keep_logs();
    let refused = why(rig.open(2, 2).await.err());
    assert_eq!(refused, "the room is over: Busy");
    Ok(())
}

/// The page is closed because of what Ana has. Only she is told so, and only if she could close something else.
#[tokio::test]
async fn too_much_open_is_said_to_whom_it_is_about() -> Result<()> {
    let rig = Rig::with_memory(2, SMALL).await?;
    let ana = UserId::generate();
    let mut hers = rig.join(0, ana, Browser::new(1)?).await?;
    let mut ben = rig.open(0, 2).await?;
    let told = |account| {
        let why = CloseReason::TooMuchOpen;
        rig.rooms().as_told_to(Some(account), rig.bodies[0], why)
    };
    assert_eq!(told(ana), CloseReason::Busy, "she has only this one");
    let _other: Tab = rig.join(1, ana, Browser::new(1)?).await?;
    assert_eq!(told(ana), CloseReason::TooMuchOpen);
    let room = room(&rig, 0).context("no room")?;
    rig.rooms().registry.close_page(&room, ana);
    // Nobody comes in any more, or the page could not go.
    let refused = rig.rooms().seat(rig.bodies[0], None).err();
    assert_eq!(refused, Some(CloseReason::Busy));
    assert_eq!(hers.end().await?, CloseReason::TooMuchOpen);
    assert_eq!(ben.end().await?, CloseReason::Busy);
    drop((hers, ben));
    rig.open(0, 3).await?;
    Ok(())
}

/// She stays on it, and others want to come.
#[tokio::test]
async fn an_open_page_of_which_most_was_deleted_gets_small_when_it_is_settled() -> Result<()> {
    let rig = Rig::new(1).await?;
    let mut ana = rig.open(0, 1).await?;
    ana.write(&"x".repeat(4 * MIB)).await?;
    ana.saved().await?;
    let room = room(&rig, 0).context("no room")?;
    assert!(room.bytes() > 4 * MIB && room.has_log());
    ana.browser.clear()?;
    ana.send_all().await?;
    ana.saved().await?;
    ana.listen(Duration::from_secs(30)).await?;
    assert!(room.bytes() < MIB && !room.has_log(), "{}", room.bytes());
    // What comes after that counts again.
    ana.write("a word").await?;
    ana.saved().await?;
    assert!(room.has_log());
    Ok(())
}

/// Mallory reads nothing of what he and Ana get at the same time, page after page.
#[tokio::test]
async fn whoever_has_read_a_page_does_not_pay_for_somebody_who_has_not() -> Result<()> {
    let rig = Rig::new(12).await?;
    for page in 0..12 {
        let mut tab = rig.open(page, 1).await?;
        tab.write(&"x".repeat(3 * MIB)).await?;
        tab.saved().await?;
        drop(tab);
        tokio::time::sleep(Duration::from_secs(120)).await;
    }
    let (ana, mallory) = (UserId::generate(), UserId::generate());
    let mut his = Vec::new();
    for page in 0..12 {
        let mut hers = rig.reserve(page, ana, Browser::new(2)?).await?;
        let theirs = rig.reserve(page, mallory, Browser::new(3)?).await?;
        hers.enter(everything()).await?;
        theirs.enter(everything()).await?;
        // Until both of them have it before them.
        tokio::time::sleep(ms(5)).await;
        hers.until(Tab::is_ready).await?;
        assert!(!hers.signs.cut_token().is_cancelled());
        drop(hers);
        // As the socket does that is cut off.
        if !theirs.signs.cut_token().is_cancelled() {
            his.push(theirs);
        }
        a_while().await;
        assert_eq!(moving(&rig).taken(Owner::Account(ana)), 0, "page {page}");
        let before = tokio::time::Instant::now();
        let letter = rig.rooms().claim_moving(payer(&rig, ana), 100, FOR_SAVES);
        assert!(letter.await.is_ok());
        assert_eq!(before.elapsed(), Duration::ZERO, "page {page}");
    }
    assert!(!his.is_empty());
    Ok(())
}

/// Mallory pastes more into the page of a team than all of them have, and nobody else gets a page any more.
#[tokio::test]
async fn whoever_fills_the_page_of_a_team_does_not_put_them_out() -> Result<()> {
    let rig = Rig::with_memory(2, SMALL).await?;
    store(&rig, 0..2, 1).await?;
    let mut team = Vec::new();
    for client in 10..20 {
        team.push(rig.open(0, client).await?);
    }
    let mallory = UserId::generate();
    let _his = rig.join(1, mallory, Browser::new(2)?).await?;
    let mut there = rig.join(0, mallory, Browser::new(3)?).await?;
    fill(&mut there, 2).await?;
    let _others = all_but(&rig, MIB).await;
    let come = async || {
        let new = payer(&rig, UserId::generate());
        rig.rooms().claim(new, Purpose::Have, 2 * MIB).await
    };
    let new = come().await;
    assert!(new.is_ok(), "his own page makes room");
    assert_eq!(still_open(&rig, 2), [0]);
    let _more = all_but(&rig, 0).await;
    assert!(come().await.is_err());
    // Also what is only for writing is used up.
    let _writers = open(&rig).weigh(
        payer(&rig, UserId::generate()).owners(Purpose::Write),
        96 * MIB - open(&rig).taken(Owner::All),
    );
    let refused = why(fill(&mut there, 1).await.err());
    assert_eq!(refused, "there is no room for it: TooMuchOpen");
    assert_eq!(still_open(&rig, 2), [0]);
    for tab in &team {
        assert_eq!(tab.closed, None);
    }
    Ok(())
}
