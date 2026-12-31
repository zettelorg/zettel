//! Somebody is mentioned in the text of pages, while the server is killed again and again.
//!
//! `ZETTEL_E2E_ROUNDS` says how many times, for a long run by hand.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;
use serde_json::json;
use zettel_api::{CreatedPage, NotificationAbout, NotificationList, PageId};
use zettel_e2e::{Member, Rounds, Stage, rounds, until};

/// Pages that somebody writes at the same time in one round.
const PAGES: usize = 8;

/// A minute goes by for everybody who waits.
const TIME_GOES_BY: &str = "UPDATE page_mentions SET due_at = now() WHERE due_at > now()";

/// Those who were told of one mention more than once, or whose mention is told and not in the inbox, or the other way
/// round.
const WRONG: &str = "SELECT coalesce(m.mention_id, n.mention_id) FROM page_mentions m
     FULL JOIN (SELECT page_id, mention_id, count(*) AS times FROM notifications
                 WHERE kind = 'page_mention' GROUP BY page_id, mention_id) n
            ON n.page_id = m.page_id AND n.mention_id = m.mention_id
    WHERE (coalesce(m.state, '') = 'told') <> (coalesce(n.times, 0) = 1) OR n.times > 1";

/// Makes pages that mention `reader`, and some time after the first of them is made, ends the server. Returns the pages
/// that the server has answered for.
async fn write_until_killed(
    stage: &mut Stage,
    writer: &Member,
    reader: &str,
    round: u32,
) -> Result<Vec<PageId>> {
    let space = stage.pages.team.id;
    let writing: FuturesUnordered<_> = (0..PAGES)
        .map(|n| {
            let markdown = format!("Ask [@her](zettel:user/{reader}) about {n}");
            let title = format!("{round} {n}");
            let new = json!({ "title": title, "space_id": space, "markdown": markdown });
            async move {
                let made = writer.call("create_page", &[]).body(&new);
                made.get::<CreatedPage>().await.map(|page| page.id)
            }
        })
        .collect();
    let mut answered = Vec::new();
    let mut writing = writing;
    // Each round at another moment of its work.
    let enough = usize::try_from(round)? % PAGES + 1;
    while answered.len() < enough
        && let Some(made) = writing.next().await
    {
        answered.push(made?);
    }
    stage.server.kill().await?;
    while let Some(made) = writing.next().await {
        answered.extend(made.ok());
    }
    Ok(answered)
}

async fn pages_told(reader: &Member) -> Result<Vec<PageId>> {
    let (mut pages, mut after) = (Vec::new(), None);
    loop {
        let mut call = reader.call("list_notifications", &[]);
        if let Some(after) = after {
            call = call.query("after", after);
        }
        let list: NotificationList = call.get().await?;
        let mentions = list.items.into_iter();
        let mentions = mentions.filter_map(|told| match told.about {
            NotificationAbout::PageMention { .. } => Some(told.page.page_id),
            NotificationAbout::CommentMention { .. }
            | NotificationAbout::Reply { .. }
            | NotificationAbout::PageComment { .. } => None,
        });
        pages.extend(mentions);
        match list.next {
            Some(next) => after = Some(next.0.to_string()),
            None => return Ok(pages),
        }
    }
}

/// **Whoever is mentioned on a page that was stored is told of it, once**, wherever the server is killed: while the page is
/// made, before its mention is due, and while people are told.
#[tokio::test]
async fn a_mention_is_told_once_however_often_the_server_is_killed() -> Result<()> {
    for rounds in rounds(6)? {
        goes_on(rounds).await?;
    }
    Ok(())
}

async fn goes_on(rounds: Rounds) -> Result<()> {
    let mut stage = Stage::new().await?;
    let reader = stage.world.a.admin.id.0.to_string();
    let mut expected = BTreeSet::new();
    for round in rounds {
        let writer = stage.member(&stage.world.a.member)?;
        expected.extend(write_until_killed(&mut stage, &writer, &reader, round).await?);
        // The next server has all of them to tell, and is killed at it.
        stage.db.run(TIME_GOES_BY, &[]).await?;
        stage.server = stage.server.settings().clone().start().await?;
        if round % 2 == 0 {
            stage.server.kill().await?;
            stage.server = stage.server.settings().clone().start().await?;
        }
    }
    until("everybody is told", async || {
        stage.db.run(TIME_GOES_BY, &[]).await?;
        let waiting = "SELECT mention_id FROM page_mentions WHERE state = 'waiting'";
        Ok(stage.db.texts(waiting, &[]).await?.is_empty())
    })
    .await?;
    let wrong = stage.db.texts(WRONG, &[]).await?;
    ensure!(wrong.is_empty(), "{wrong:?}");
    let told = pages_told(&stage.member(&stage.world.a.admin)?).await?;
    let once: BTreeSet<PageId> = told.iter().copied().collect();
    assert_eq!(once.len(), told.len(), "somebody was told twice of a page");
    let missing: Vec<_> = expected.difference(&once).collect();
    assert!(missing.is_empty(), "nobody was told of {missing:?}");
    assert!(expected.len() >= PAGES, "{expected:?}");
    stage.end().await
}

/// What somebody types into a page that they have open: the mention is in the log of the page, and is found there by the
/// next server.
#[tokio::test]
async fn what_was_typed_before_the_server_was_killed_is_told_by_the_next() -> Result<()> {
    let mut stage = Stage::new().await?;
    let a = &stage.world.a;
    let (writer, page) = (stage.member(&a.member)?, stage.pages.child);
    let reader = stage.world.a.admin.id;
    let line = format!("Ask [@her](zettel:user/{})", reader.0);
    let body = json!({ "mode": "append", "markdown": line });
    writer
        .call("write_page", &[&page])
        .body(&body)
        .get::<serde_json::Value>()
        .await?;
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let admin = stage.member(&stage.world.a.admin)?;
    until("she is told", async || {
        stage.db.run(TIME_GOES_BY, &[]).await?;
        Ok(pages_told(&admin).await? == [page])
    })
    .await?;
    stage.end().await
}
