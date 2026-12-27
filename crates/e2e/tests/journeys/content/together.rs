//! Three people type, and two programs write on the same page.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use tokio::sync::watch;
use zettel_api::{MarkdownBody, WriteMarkdown, WrittenMarkdown};
use zettel_e2e::{Stage, until};
use zettel_test_support::{Browser, PageClient};

use super::programs::{AtAShell, Helper};
use super::{at, lines, think};

/// So many lines everybody types at least, however fast the programs are.
const LINES: usize = 5;

/// Types a line and waits, until everybody else is done.
async fn type_until(
    mut open: PageClient,
    name: &str,
    pause: Duration,
    is_over: watch::Receiver<bool>,
) -> Result<(PageClient, Vec<String>)> {
    let mut typed = Vec::new();
    while typed.len() < LINES || !*is_over.borrow() {
        let line = format!("{name} {}.", typed.len());
        open.write(&line).await?;
        typed.push(line);
        open.listen(pause).await?;
    }
    open.saved().await?;
    ensure!(open.gone.is_none(), "{:?}", open.gone);
    Ok((open, typed))
}

#[tokio::test]
async fn three_people_type_while_a_script_and_an_assistant_write() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.root);
    let owner = stage.member(&a.owner)?;
    let start = WriteMarkdown::Replace {
        markdown: "Counted to 0;\n\nThe end\n".to_owned(),
        expected: None,
    };
    let start = owner.call("write_page", &[&page]).body(&start);
    let began = Instant::now();
    start.get::<WrittenMarkdown>().await?;
    let read = owner.call("read_page", &[&page]);
    read.get::<MarkdownBody>().await?;
    // Somebody who types a line in half a second is fast. A program is refused if the page changes between its
    // reading and its writing, so there have to be pauses that are long enough for that on this machine.
    let pause = (began.elapsed() * 8).max(Duration::from_millis(400));

    let script = AtAShell::new(&stage, &a.admin, page).await?;
    let mut helper = Helper::new(&stage, &a.member, page).await?;
    let over = watch::Sender::new(false);
    let mut people = Vec::new();
    for (who, name, client) in [
        (&a.owner, "Olga", 1),
        (&a.admin, "Adam", 2),
        (&a.member, "Mia", 3),
    ] {
        let open = PageClient::open(at(&stage, page), who, Browser::new(client)?).await?;
        people.push(type_until(open, name, pause, over.subscribe()));
    }
    let programs = async {
        let adding = async {
            for number in 0..8 {
                script.append(&format!("Added {number}.")).await?;
                think(number).await?;
            }
            for number in 0..3 {
                script.save_with(&format!("Saved {number}.")).await?;
            }
            anyhow::Ok(())
        };
        let counting = async {
            for number in 0..8 {
                let (old, new) = (format!("to {number};"), format!("to {};", number + 1));
                helper.correct(&old, &new).await?;
            }
            anyhow::Ok(())
        };
        let done = tokio::try_join!(adding, counting);
        over.send_replace(true);
        done.map(drop)
    };
    let typing = futures_util::future::try_join_all(people);
    let ((), typed) = tokio::try_join!(programs, typing)?;
    ensure!(helper.asked >= 8, "nobody was asked");

    let mut expected = BTreeSet::from(["Counted to 8;".to_owned(), "The end".to_owned()]);
    expected.extend((0..8).map(|number| format!("Added {number}.")));
    expected.extend((0..3).map(|number| format!("Saved {number}.")));
    let mut tabs = Vec::new();
    for (tab, lines) in typed {
        expected.extend(lines);
        tabs.push(tab);
    }
    let read = owner.call("read_page", &[&page]).get::<MarkdownBody>();
    let read = lines(&read.await?.markdown);
    let found: BTreeSet<_> = read.iter().cloned().collect();
    assert_eq!(found, expected);
    assert_eq!(read.len(), expected.len(), "something is there twice");
    // Everybody sees the same.
    for tab in &mut tabs {
        tab.until(|tab| tab.browser.lines().is_ok_and(|seen| seen == read))
            .await?;
    }
    // And it can be had back: a version is kept from before each change that took something away.
    let kept = "SELECT 1::text FROM page_revision WHERE page_id = $1::uuid";
    until("versions are kept", async || {
        Ok(stage.db.texts(kept, &[&page.0.to_string()]).await?.len() > 8)
    })
    .await?;
    stage.end().await
}
