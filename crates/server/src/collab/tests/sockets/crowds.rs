//! Many sockets at once, of one person and of many.

use anyhow::Result;
use futures_util::future::try_join_all;
use zettel_api::{PageId, WorkspaceRole};
use zettel_test_support::fixtures::Actor;
use zettel_test_support::page_client::{Address, Gone, PageClient, ROOMY, connect};
use zettel_test_support::{Browser, until_some};

use super::{Rig, ms};
use crate::{Collab, Cpu};

#[tokio::test]
async fn a_ninth_tab_with_the_same_page_is_told_to_close_one() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, a) = (rig.pages.root, &rig.world.a);
    let mut tabs = Vec::new();
    for client in 1..=8 {
        tabs.push(rig.open(page, &a.member, client).await?);
    }
    let mut ninth = PageClient::join(rig.at(page), &a.member, Browser::new(9)?).await?;
    assert_eq!(ninth.end().await?, Gone::Closed(4429));
    // Another page, and another person.
    rig.open(rig.pages.child, &a.member, 9).await?;
    rig.open(page, &a.owner, 10).await?;
    tabs.pop();
    until_some("there is a place for the tab again", async || {
        let mut tab = PageClient::join(rig.at(page), &a.member, Browser::new(9)?).await?;
        tab.until(|tab| tab.gone.is_some() || tab.level().is_some())
            .await?;
        Ok(tab.gone.is_none().then_some(tab))
    })
    .await?;
    rig.stop().await
}

/// Opens the page, types `line` if there is one, and stays until everything that was typed in this browser is saved. It
/// comes back when it is told to, as a browser does.
async fn stay_until_saved(
    rig: &Rig,
    page: PageId,
    person: &Actor,
    mut browser: Browser,
    mut line: Option<&str>,
) -> Result<Browser> {
    while line.is_some() || browser.unsettled() > 0 {
        // The server cannot say at once whether they may, because everybody asks at once. They ask until it can.
        let stream = until_some("the server says that they may come in", async || {
            Ok(connect(rig.at(page), person, ROOMY).await?.ok())
        })
        .await?;
        let join = browser.join()?;
        let mut tab = PageClient {
            browser,
            stream,
            gone: None,
        };
        // An error is heard of next, as below.
        let _ = tab.send(join).await;
        while tab.gone.is_none() && (line.is_some() || tab.browser.unsettled() > 0) {
            tab.listen(ms(100)).await?;
            if tab.level().is_some() {
                if let Some(line) = line.take() {
                    tab.browser.type_line(line)?;
                }
                // An error is a connection that has just ended.
                let _ = tab.send_all().await;
            }
        }
        browser = tab.browser;
    }
    Ok(browser)
}

/// After a restart, everybody comes back at the same moment, each with what they had and something typed. All of it is
/// saved in the end, once, however long that takes. `typing/measure.rs` in `crates/e2e` does it with 300.
#[tokio::test]
async fn forty_people_come_back_at_once() -> Result<()> {
    let rig = Rig::new().await?;
    let mut people = Vec::new();
    for number in 0..40 {
        let name = format!("Person {number}");
        let person = rig
            .world
            .a
            .person(&rig.test_db, &name, WorkspaceRole::Member);
        people.push(person.await?);
    }
    let pages = [rig.pages.root, rig.pages.child, rig.pages.extended];
    let come = people.iter().enumerate().map(async |(number, person)| {
        let page = pages[number % 3];
        let browser = Browser::new(u32::try_from(number)? + 1)?;
        let browser = stay_until_saved(&rig, page, person, browser, Some("before"));
        let mut browser = browser.await?;
        browser.type_line("while the server was away")?;
        anyhow::Ok((page, browser))
    });
    let browsers = try_join_all(come).await?;
    let rig = rig.restart().await?;
    let back = browsers.into_iter().zip(&people);
    let back = back.map(async |((page, browser), person)| {
        stay_until_saved(&rig, page, person, browser, None).await
    });
    try_join_all(back).await?;
    for (number, page) in pages.into_iter().enumerate() {
        let there = 2 * people.iter().skip(number).step_by(3).count();
        assert_eq!(rig.stored(page, |page| page.rows.len()), there);
    }
    rig.stop().await
}

/// A server that may not write bodies says so to whoever opens one, and does everything else.
#[tokio::test]
async fn without_a_store_every_page_is_closed() -> Result<()> {
    let rig = Rig::new().await?;
    let state = rig
        .state
        .clone()
        .with_collab(Collab::closed(Cpu::default()));
    let (server, _serving) = super::serve(state).await?;
    let at = Address {
        server,
        ..rig.at(rig.pages.root)
    };
    let member = &rig.world.a.member;
    let mut tab = PageClient::join(at, member, Browser::new(1)?).await?;
    assert_eq!(tab.end().await?, Gone::Closed(1012));
    rig.stop().await
}

/// Nobody has said anything yet, and the server stops. It does not wait for them.
#[tokio::test]
async fn a_server_that_stops_waits_for_nobody_who_says_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let (page, member) = (rig.pages.root, &rig.world.a.member);
    let silent = connect(rig.at(page), member, ROOMY).await?;
    let mut silent = PageClient {
        browser: Browser::new(1)?,
        stream: silent.map_err(|status| anyhow::anyhow!("refused: {status}"))?,
        gone: None,
    };
    let mut open = rig.open(page, member, 2).await?;
    // It would wait an hour for the first word of a client.
    rig.state.collab().stop().await;
    assert_eq!(silent.end().await?, Gone::Closed(1001));
    assert_eq!(open.end().await?, Gone::Closed(1001));
    let mut late = PageClient::join(rig.at(page), member, Browser::new(3)?).await?;
    assert_eq!(late.end().await?, Gone::Closed(1001));
    rig.stop().await
}
