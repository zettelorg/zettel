//! People type on a page while programs write on it. Nobody's words are lost, whoever comes first.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Result, ensure};
use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, PageId};
use zettel_server::Lane;
use zettel_test_support::{PageClient, Seen, until, until_seen};

use super::support::{Stage, append, exchange, replace};

/// Types lines and waits a moment after each, like somebody who thinks.
async fn type_lines(mut who: PageClient, name: &'static str, count: usize) -> Result<PageClient> {
    for number in 0..count {
        who.write(&format!("{name} {number}.")).await?;
        let pause = Duration::from_millis(15 + 7 * (number as u64 % 5));
        let hearing = who.until(|_| false);
        // It hears what the others write meanwhile.
        if let Ok(heard) = tokio::time::timeout(pause, hearing).await {
            heard?;
        }
    }
    who.saved().await?;
    Ok(who)
}

/// Each program does something else, again and again, as it is told: after `body_changed` it reads the page
/// again, and after `page_busy` it sends the same once more.
struct Program<'a> {
    stage: &'a Stage,
    page: PageId,
}

impl Program<'_> {
    async fn until_done(&self, make: impl AsyncFn() -> Result<Value>) -> Result<()> {
        until_seen("the program has written", async || {
            let answer = self.stage.write(self.page, make().await?).await?;
            if answer.status == StatusCode::OK {
                return Ok(Seen::Yes(()));
            }
            let code = answer.error()?.code;
            ensure!(
                matches!(code, ApiErrorCode::BodyChanged | ApiErrorCode::PageBusy),
                "{answer:?}"
            );
            Ok(Seen::NotYet(format!("{code:?}")))
        })
        .await
    }

    async fn append(&self, count: usize) -> Result<()> {
        for number in 0..count {
            let line = append(&format!("Added {number}."));
            self.until_done(async || Ok(line.clone())).await?;
        }
        Ok(())
    }

    /// Counts up in the first line, one word at a time. If two did it for the same version, a number would be
    /// missing.
    async fn count(&self, times: usize) -> Result<()> {
        for number in 0..times {
            let (old, new) = (format!("count {number};"), format!("count {};", number + 1));
            self.until_done(async || {
                let read = self.stage.markdown(self.page).await?;
                Ok(exchange(&old, &new, &read))
            })
            .await?;
        }
        Ok(())
    }

    /// Replaces the whole page by what it has read, with one line more at the end.
    async fn rewrite(&self, times: usize) -> Result<()> {
        for number in 0..times {
            self.until_done(async || {
                let read = self.stage.markdown(self.page).await?;
                let all = format!("{}\nRewritten {number}.\n", read.markdown);
                Ok(replace(&all, json!(read.version)))
            })
            .await?;
        }
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_people_type_while_programs_add_correct_and_replace() -> Result<()> {
    const LINES: usize = 25;
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let start = replace("count 0;\n", Value::Null);
    stage.write(page, start).await?.json::<Value>()?;
    let a = &stage.world.a;
    let mut people = JoinSet::new();
    for (who, name, client) in [
        (&a.member, "Mia", 7001),
        (&a.owner, "Olga", 7002),
        (&a.admin, "Adam", 7003),
    ] {
        let open = stage.open(page, who, client).await?;
        people.spawn(type_lines(open, name, LINES));
    }
    let program = Program {
        stage: &stage,
        page,
    };
    tokio::try_join!(program.append(15), program.count(10), program.rewrite(5))?;
    let mut tabs = Vec::new();
    while let Some(typed) = people.join_next().await {
        tabs.push(typed??);
    }

    let lines = stage.lines(page).await?;
    let mut expected: BTreeSet<String> = BTreeSet::from(["count 10;".to_owned()]);
    for name in ["Mia", "Olga", "Adam"] {
        expected.extend((0..LINES).map(|number| format!("{name} {number}.")));
    }
    expected.extend((0..15).map(|number| format!("Added {number}.")));
    expected.extend((0..5).map(|number| format!("Rewritten {number}.")));
    let found: BTreeSet<String> = lines.iter().cloned().collect();
    assert_eq!(found, expected, "something is missing, or too much");
    assert_eq!(lines.len(), expected.len(), "something is there twice");
    for tab in &mut tabs {
        tab.until(|tab| tab.browser.lines().is_ok_and(|seen| seen == lines))
            .await?;
    }
    stage.close().await
}

/// Whoever says that anything may go replaces what is there, and nothing that comes after it. What was there
/// can be had back, to the last letter.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_replaced_unread_is_kept_as_it_was_and_later_words_stay() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let mut mia = stage.open(page, stage.member(), 7001).await?;
    for round in 0..15 {
        let program = async {
            let all = replace(&format!("Round {round}.\n"), Value::Null);
            loop {
                let answer = stage.write(page, all.clone()).await?;
                if answer.status == StatusCode::OK {
                    return anyhow::Ok(());
                }
                let code = answer.error()?.code;
                ensure!(code == ApiErrorCode::PageBusy, "{answer:?}");
            }
        };
        let typing = async {
            for number in 0..4 {
                mia.write(&format!("Mia {round}/{number}.")).await?;
            }
            mia.saved().await
        };
        tokio::try_join!(program, typing)?;
    }
    let mut seen: BTreeSet<String> = stage.lines(page).await?.into_iter().collect();
    let kept = "SELECT search.line FROM page_revision r, LATERAL (
                  SELECT b #>> '{content,text,0,text}' AS line FROM jsonb_array_elements(r.blocks) b) search
                 WHERE r.page_id = $1::uuid";
    let kept = stage.db.texts(kept, &[&page.0.to_string()]).await?;
    seen.extend(kept.into_iter().flatten());
    for round in 0..15 {
        for number in 0..4 {
            let line = format!("Mia {round}/{number}.");
            ensure!(seen.contains(&line), "{line} is nowhere");
        }
    }
    stage.close().await
}

/// They have not heard that the paragraph is gone, and type into it. The words come back below.
#[tokio::test]
async fn words_typed_into_what_a_program_removes_come_back() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let mut mia = stage.open(page, stage.member(), 7001).await?;
    mia.browser.type_into_first("Not seen by the program: ")?;
    let read = stage.markdown(page).await?;
    let all = replace("Something else\n", json!(read.version));
    stage.write(page, all).await?.json::<Value>()?;
    // The program was first. Now her words arrive.
    mia.send_all().await?;
    mia.saved().await?;
    let gone = mia.browser.lines()?;
    ensure!(!gone.concat().contains("The plan"), "{gone:?}");
    drop(mia);
    let lines = until_seen("her words are there", async || {
        let lines = stage.lines(page).await?;
        let has_them = lines
            .iter()
            .any(|line| line.contains("Not seen by the program"));
        Ok(if has_them {
            Seen::Yes(lines)
        } else {
            Seen::NotYet(format!("{lines:?}"))
        })
    })
    .await?;
    ensure!(lines.contains(&"Something else".to_owned()), "{lines:?}");
    stage.close().await
}

/// An index is being made, and twenty people search, and none of that gets anywhere. Whoever types notices nothing:
/// what they write is saved, others see it, programs read it, and the server says that it is ready.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_who_types_waits_for_a_search_or_an_index() -> Result<()> {
    let stage = Stage::new().await?;
    type_beside_searches(&stage).await?;
    stage.close().await
}

async fn type_beside_searches(stage: &Stage) -> Result<()> {
    let page = stage.pages.root;
    let state = stage.app.state()?.clone();
    let (finish, finished) = tokio::sync::watch::channel(false);
    let mut busy = JoinSet::new();
    // More than there are places in either lane.
    for lane in [Lane::Search, Lane::Index].repeat(16) {
        let (cpu, mut finished) = (state.cpu().clone(), finished.clone());
        let runtime = tokio::runtime::Handle::current();
        busy.spawn(async move {
            let work = move || {
                runtime.block_on(async move { finished.wait_for(|it| *it).await.map(drop).is_ok() })
            };
            cpu.run(lane, work).await.is_ok()
        });
    }
    let search = json!({ "text": "words", "typing": "complete", "filters": [], "sort": "best" });
    let uri = crate::tenancy::uri(&stage.world.a, "/search");
    let mut searches = Vec::new();
    for _ in 0..20 {
        let ask = crate::tenancy::send(
            &stage.app,
            stage.member(),
            axum::http::Method::POST,
            &uri,
            search.clone(),
        );
        searches.push(Box::pin(ask));
    }
    let all = futures_util::future::try_join_all(searches);
    let typing = async {
        let mut mia = stage.open(page, stage.member(), 7001).await?;
        let mut olga = stage.open(page, &stage.world.a.owner, 7002).await?;
        for number in 0..5 {
            let line = format!("Some words {number}.");
            mia.write(&line).await?;
            mia.saved().await?;
            olga.until(|olga| {
                olga.browser
                    .lines()
                    .is_ok_and(|lines| lines.contains(&line))
            })
            .await?;
        }
        until("her last words are there", async || {
            Ok(stage
                .lines(page)
                .await?
                .contains(&"Some words 4.".to_owned()))
        })
        .await?;
        let ready = stage.app.get("/api/ready").await?;
        ensure!(ready.status == StatusCode::OK, "{ready:?}");
        // Until now, nobody who searches has got an answer.
        finish.send_replace(true);
        anyhow::Ok(())
    };
    let mut all = std::pin::pin!(all);
    tokio::select! {
        answers = &mut all => anyhow::bail!("the lanes were not full: {answers:?}"),
        typed = typing => typed?,
    }
    for answer in all.await? {
        ensure!(answer.status == StatusCode::OK, "{answer:?}");
    }
    while let Some(done) = busy.join_next().await {
        ensure!(done?, "the work did not end");
    }
    Ok(())
}
