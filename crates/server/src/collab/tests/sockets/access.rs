//! Access that ends, or goes down or up, at every moment of a visit. The changes are real ones, over HTTP.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result};
use futures_util::StreamExt as _;
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::watch;
use zettel_api::{AccessLevel, EditRefusal, WorkspaceRole};
use zettel_db::Committed;
use zettel_test_support::fixtures::{Actor, PASSWORD, World};

use super::{Rig, ms, patient};
use crate::collab::Setup;
use crate::collab::socket::PagePace;
use crate::collab::tests::store::{At, Door, Fate};
use crate::http::Pace;
use zettel_test_support::Browser;
use zettel_test_support::page_client::{Gone, PageClient, ROOMY, connect};

const FORBIDDEN: Gone = Gone::Closed(4403);

/// One request: method, the path in the workspace, and the body.
type Change = (Method, String, Value);

fn restrict(rig: &Rig) -> Change {
    let rest = format!("/pages/{}/access/restrict", rig.pages.root.0);
    (Method::POST, rest, json!({ "keep": "only_me" }))
}

/// Everybody's level on the page.
fn everybody_may(rig: &Rig, level: &str) -> Change {
    let rest = format!("/spaces/{}/access", rig.pages.team.id.0);
    let change = json!({
        "grantee": { "kind": "everyone" },
        "change": { "change": "set", "level": level },
    });
    (Method::PUT, rest, change)
}

fn move_away(rig: &Rig) -> Change {
    let rest = format!("/pages/{}/move", rig.pages.root.0);
    let body = json!({
        "parent": { "in": "space", "space_id": rig.pages.empty.id },
        "order": { "to": "last" },
        "access_change": "accept",
    });
    (Method::POST, rest, body)
}

fn remove_member(rig: &Rig) -> Change {
    let rest = format!("/members/{}", rig.world.a.member.id.0);
    (Method::DELETE, rest, Value::Null)
}

/// Each on a server of its own: the member has the page open and is typing, and the owner does something.
#[tokio::test]
async fn whoever_loses_a_page_is_out_at_once() -> Result<()> {
    let changes: [fn(&Rig) -> Change; 3] = [restrict, move_away, remove_member];
    for (number, change) in changes.into_iter().enumerate() {
        let rig = Rig::new().await?;
        let (page, a) = (rig.pages.root, &rig.world.a);
        let mut ben = rig.open(page, &a.member, 1).await?;
        let mut ana = rig.open(page, &a.owner, 2).await?;
        ben.write("before").await?;
        ben.saved().await?;
        let (method, rest, body) = change(&rig);
        rig.send(&a.owner, method, &rest, body).await?;
        ana.write("secret").await?;
        ana.saved().await?;
        assert_eq!(ben.end().await?, FORBIDDEN, "change {number}");
        assert_eq!(ben.lines(), ["before"], "change {number}");
        // What he typed when he could stays.
        ana.until(|ana| ana.lines().len() == 2).await?;
        rig.stop().await?;
    }
    Ok(())
}

#[tokio::test]
async fn credentials_that_end_close_their_sockets_and_no_others() -> Result<()> {
    let rig = Rig::new().await?;
    let World { a, .. } = &rig.world;
    let page = rig.pages.root;
    let elsewhere = a.member.elsewhere(rig.test_db.pool()).await?;
    let mut here = rig.open(page, &a.member, 1).await?;
    let mut there = rig.open(page, &elsewhere, 2).await?;
    let path = format!("/api/me/sessions/{}", elsewhere.session.0);
    rig.send_to(&a.member, Method::DELETE, &path, Value::Null)
        .await?;
    assert_eq!(there.end().await?, Gone::Closed(4401));

    // The browser that changes the password comes back with its new cookie.
    let elsewhere = a.member.elsewhere(rig.test_db.pool()).await?;
    let mut there = rig.open(page, &elsewhere, 3).await?;
    let passwords = json!({ "current": PASSWORD, "new": "a better horse battery" });
    rig.send_to(&a.member, Method::PUT, "/api/me/password", passwords)
        .await?;
    assert_eq!(here.end().await?, Gone::Closed(1012));
    assert_eq!(there.end().await?, Gone::Closed(4401));

    let mut owner = rig.open(page, &a.owner, 4).await?;
    let sure = format!("?confirm={}", a.slug);
    rig.send(&a.owner, Method::DELETE, &sure, Value::Null)
        .await?;
    assert_eq!(owner.end().await?, Gone::Closed(4404));
    rig.stop().await
}

#[tokio::test]
async fn a_level_goes_down_and_up_while_somebody_types() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    assert_eq!(ben.level(), Some(AccessLevel::Edit));
    ben.write("allowed").await?;
    let (method, rest, body) = everybody_may(&rig, "view");
    rig.send(&a.owner, method, &rest, body).await?;
    ben.until(|ben| ben.level() == Some(AccessLevel::View))
        .await?;
    ben.saved().await?;
    ben.write("too late").await?;
    ben.until(|ben| ben.refusal().is_some()).await?;
    assert_eq!(ben.refusal(), Some(EditRefusal::NotAllowed));
    assert_eq!(
        (ben.browser.unsettled(), ben.gone),
        (1, None),
        "he may read on"
    );

    // He may again, and his socket has to be a new one, because it takes nothing any more.
    let (method, rest, body) = everybody_may(&rig, "edit");
    rig.send(&a.owner, method, &rest, body).await?;
    assert_eq!(ben.end().await?, Gone::Closed(1012));
    let mut ben = PageClient::open(rig.at(page), &a.member, ben.browser).await?;
    ben.saved().await?;
    assert_eq!(rig.stored(page, |page| page.rows.len()), 2);

    let trash = format!("/pages/{}/trash", page.0);
    rig.send(&a.owner, Method::POST, &trash, Value::Null)
        .await?;
    ben.until(|ben| ben.level() == Some(AccessLevel::View))
        .await?;
    let restore = format!("/pages/{}/restore", page.0);
    rig.send(
        &a.owner,
        Method::POST,
        &restore,
        json!({ "to": "original" }),
    )
    .await?;
    ben.until(|ben| ben.level() == Some(AccessLevel::Edit))
        .await?;
    ben.write("and on").await?;
    ben.saved().await?;

    rig.send(&a.owner, Method::POST, &trash, Value::Null)
        .await?;
    let for_good = format!("/pages/{}", page.0);
    rig.send(&a.owner, Method::DELETE, &for_good, Value::Null)
        .await?;
    assert_eq!(ben.end().await?, FORBIDDEN);
    rig.stop().await
}

/// A week of entries is waiting, and he was here before. The socket is open, and has not joined yet.
#[tokio::test]
async fn whoever_is_removed_between_the_upgrade_and_the_join_gets_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    ben.write("known").await?;
    ben.saved().await?;
    let mut browser = ben.browser;
    drop(ben.stream);
    let mut ana = rig.open(page, &a.owner, 2).await?;
    for _ in 0..1_500 {
        ana.browser.type_into_first("secret ")?;
    }
    ana.send_all().await?;
    ana.saved().await?;

    let opened = connect(rig.at(page), &a.member, ROOMY).await?;
    let mut stream = opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?;
    // Not by a change that is announced: the look before the first letter has to find it.
    let gone = "DELETE FROM memberships WHERE user_id = $1::uuid";
    let id = a.member.id.0.to_string();
    rig.test_db.run(gone, &[&id]).await?;
    let join = browser.join()?;
    futures_util::SinkExt::send(&mut stream, join.into()).await?;
    let mut heard = Vec::new();
    while let Some(Ok(message)) = stream.next().await {
        if !message.is_ping() {
            heard.push(message);
        }
    }
    assert!(
        heard.len() == 1 && heard[0].is_close(),
        "{} messages",
        heard.len()
    );
    rig.stop().await
}

/// The page takes long to load, or the log to read, and meanwhile he is removed.
#[tokio::test]
async fn whoever_is_removed_while_the_page_loads_gets_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ana = rig.open(page, &a.owner, 2).await?;
    ana.write("secret").await?;
    ana.saved().await?;
    rig.store.door(At::Reads, Door::Shut);
    let mut ben = PageClient::join(rig.at(page), &a.member, Browser::new(1)?).await?;
    ben.listen(ms(50)).await?;
    let (method, rest, body) = remove_member(&rig);
    rig.send(&a.owner, method, &rest, body).await?;
    rig.store.door(At::Reads, Door::Open);
    assert_eq!(ben.end().await?, FORBIDDEN);
    assert_eq!(ben.browser.point, None, "he got something");
    rig.stop().await
}

/// He reads slowly, so that parts of the log are still to be sent when he is removed.
#[tokio::test]
async fn whoever_is_removed_in_the_middle_of_the_log_gets_no_more_of_it() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    ben.write("known").await?;
    ben.saved().await?;
    let mut browser = ben.browser;
    drop(ben.stream);
    let mut ana = rig.open(page, &a.owner, 2).await?;
    // Eight parts of the log, which has up to 1 MiB in each.
    for _ in 0..24 {
        ana.write(&"secret ".repeat(40_000)).await?;
    }
    ana.saved().await?;
    let opened = connect(rig.at(page), &a.member, 4 * 1024).await?;
    let join = browser.join()?;
    let mut ben = PageClient {
        browser,
        stream: opened.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    };
    ben.send(join).await?;
    ben.until(|ben| ben.browser.entries > 0).await?;
    let (method, rest, body) = remove_member(&rig);
    rig.send(&a.owner, method, &rest, body).await?;
    assert_eq!(ben.end().await?, FORBIDDEN);
    // One part was on its way, and maybe the one after it.
    assert!(ben.browser.entries <= 9, "{} entries", ben.browser.entries);
    rig.stop().await
}

/// Holds the table that every look needs, until the door of the test opens.
const HOLD_MEMBERS: &str = "DO $$ BEGIN LOCK TABLE memberships; PERFORM wait_at_door(); END $$";

/// The database cannot say whether somebody may still be here. So they stay, and get nothing of the page
/// until it can, and nothing that they type is taken. When it can, whoever still may goes on as if nothing had been.
#[tokio::test]
async fn while_nobody_knows_who_may_read_nothing_is_shown() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    let mut ana = rig.open(page, &a.owner, 2).await?;
    // Nobody announces it.
    let gone = "DELETE FROM memberships WHERE user_id = $1::uuid";
    let id = a.member.id.0.to_string();
    rig.test_db.run(gone, &[&id]).await?;
    rig.test_db.shut_door().await?;
    let holding = rig.test_db.run(HOLD_MEMBERS, &[]);
    let story = async {
        rig.test_db.until_at_door(1).await?;
        let rooms = rig.state.collab().rooms.as_ref();
        let watchers = &rooms.context("no rooms")?.watchers;
        // This is taken in time, and is saved only after that.
        rig.store.decide(|_| Fate::Held);
        ana.write("on its way").await?;
        zettel_test_support::until("the save has begun", async || {
            Ok(!rig.store.calls().is_empty())
        })
        .await?;
        watchers.hear(&Committed::Resync);
        rig.store.let_go();
        // She hears that it is, for that tells nothing of the page.
        ana.saved().await?;
        rig.store.decide(|_| Fate::Stored);
        ana.write("secret").await?;
        ben.write("too late").await?;
        // Longer than a look waits for the table.
        ben.listen(Duration::from_secs(7)).await?;
        assert_eq!((ben.gone, ben.browser.entries), (None, 0));
        assert_eq!(rig.stored(page, |page| page.rows.len()), 1);
        rig.test_db.open_door().await?;
        assert_eq!(ben.end().await?, FORBIDDEN);
        assert_eq!(ben.browser.entries, 0);
        ana.write("she may go on").await?;
        ana.saved().await?;
        assert_eq!(rig.stored(page, |page| page.rows.len()), 3);
        Ok(())
    };
    let (_, ()) = tokio::try_join!(holding, story)?;
    rig.stop().await
}

/// Nobody announces that a session expires. So everybody is looked at from time to time, here more often than by a
/// server.
#[tokio::test]
async fn a_session_that_expires_is_noticed() -> Result<()> {
    let setup = patient();
    assert_eq!(setup.pace.open.check, Duration::from_secs(5 * 60));
    let open = Pace {
        check: ms(100),
        ..setup.pace.open
    };
    let pace = PagePace { open, ..setup.pace };
    let rig = Rig::with(Setup { pace, ..setup }).await?;
    let mut ben = rig.open(rig.pages.root, &rig.world.a.member, 1).await?;
    ben.write("still signed in").await?;
    ben.saved().await?;
    ben.listen(ms(300)).await?;
    assert_eq!(ben.gone, None);
    let expired = "UPDATE sessions SET expires_at = now()";
    rig.test_db.run(expired, &[]).await?;
    assert_eq!(ben.end().await?, Gone::Closed(4401));
    rig.stop().await
}

/// What was taken before the change is stored, though nothing can be saved at the moment, and she is told
/// what was not.
#[tokio::test]
async fn what_was_typed_before_access_ended_is_stored_though_the_database_is_slow() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut ben = rig.open(page, &a.member, 1).await?;
    rig.store.decide(|_| Fate::Fails);
    ben.write("typed in time").await?;
    ben.listen(ms(50)).await?;
    let (method, rest, body) = everybody_may(&rig, "view");
    rig.send(&a.owner, method, &rest, body).await?;
    ben.until(|ben| ben.level() == Some(AccessLevel::View))
        .await?;
    ben.write("too late").await?;
    ben.until(|ben| ben.refusal().is_some()).await?;
    rig.store.decide(|_| Fate::Stored);
    ben.until(|ben| ben.browser.unsettled() == 1).await?;
    assert_eq!(rig.stored(page, |page| page.rows.len()), 1);
    rig.stop().await
}

/// Fifty people of one workspace have to be looked up again at once, and another one is being typed in.
#[tokio::test]
async fn everybody_is_looked_up_again_without_a_break_for_anybody() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut tabs = Vec::new();
    for client in 0..50 {
        let actor: &Actor = [&a.member, &a.admin, &a.owner][client as usize % 3];
        let page = [page, rig.pages.child, rig.pages.extended][client as usize / 3 % 3];
        tabs.push(rig.open(page, actor, client + 1).await?);
    }
    let before = std::time::Instant::now();
    let (method, rest, body) = everybody_may(&rig, "view");
    rig.send(&a.owner, method, &rest, body).await?;
    let mut lowered = 0;
    for tab in &mut tabs {
        if tab.level() == Some(AccessLevel::Edit) {
            tab.until(|tab| tab.level() == Some(AccessLevel::View))
                .await?;
            lowered += 1;
        }
    }
    println!("{lowered} of 50 were lowered within {:?}", before.elapsed());
    assert!(lowered >= 17);
    rig.stop().await
}

/// He types without a pause, and there are many others to be looked up. From the moment at which the owner is told
/// that he may not edit any more, nothing that he types is stored.
#[tokio::test]
async fn nothing_that_comes_in_after_the_answer_is_stored() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut crowd = Vec::new();
    for number in 0..40 {
        let name = format!("Person {number}");
        let person = a.person(&rig.test_db, &name, WorkspaceRole::Member).await?;
        for tab in 0..5 {
            let client = 1_000 + number * 5 + tab;
            crowd.push(rig.open(rig.pages.child, &person, client).await?);
        }
    }
    for round in 0..6_u32 {
        let mut ben = rig.open(page, &a.member, round + 1).await?;
        let before = rig.stored(page, |page| page.rows.len());
        let answered = AtomicBool::new(false);
        let typed = watch::Sender::new(0_usize);
        let typing = async {
            let mut in_time = 0;
            // On after the answer, with many lines more.
            let mut late = 0;
            while late < 60 {
                if answered.load(Ordering::Relaxed) {
                    late += 1;
                } else {
                    in_time += 1;
                }
                ben.browser.type_line("on and on")?;
                // He may have been told already.
                let _ = ben.send_all().await;
                typed.send_replace(in_time + late);
                // The next line as soon as the server has taken this one, or has said that it takes no more.
                ben.until(|ben| ben.browser.unsettled() == 0 || ben.refusal().is_some())
                    .await?;
                // The owner gets a turn too, also when he hears nothing any more.
                tokio::task::yield_now().await;
            }
            anyhow::Ok(in_time)
        };
        let changing = async {
            // In the middle of his typing.
            typed.subscribe().wait_for(|typed| *typed >= 20).await?;
            let (method, rest, body) = everybody_may(&rig, "view");
            rig.send(&a.owner, method, &rest, body).await?;
            answered.store(true, Ordering::Relaxed);
            Ok(())
        };
        let (in_time, ()) = tokio::try_join!(typing, changing)?;
        ben.listen(ms(100)).await?;
        let stored = rig.stored(page, |page| page.rows.len()) - before;
        assert!(stored > 0 && stored <= in_time, "{stored} of {in_time}");
        let (method, rest, body) = everybody_may(&rig, "edit");
        rig.send(&a.owner, method, &rest, body).await?;
    }
    drop(crowd);
    rig.stop().await
}
