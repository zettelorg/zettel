//! Somebody goes back to an older version of a page that others have open.

use std::collections::BTreeSet;
use std::pin::pin;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use tokio::sync::watch;
use zettel_api::{
    ApiErrorCode, MarkdownBody, MarkdownWrite, PageId, RestoredVersion, VersionCause, VersionId,
    VersionList, VersionMarkdown, WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{CallError, Member, Stage};
use zettel_test_support::{Browser, PageClient};

use super::{at, lines, settled, think};
use crate::imports::gate;

/// So many lines are typed at least before the old version comes back, and after it.
const LINES: usize = 5;

async fn replace(member: &Member, page: PageId, text: &str) -> Result<()> {
    let all = WriteMarkdown::from(MarkdownWrite::Replace {
        markdown: text.to_owned(),
        expected: None,
    });
    let write = member.call("write_page", &[&page]).body(&all);
    write.get::<WrittenMarkdown>().await?;
    Ok(())
}

async fn read(member: &Member, page: PageId) -> Result<Vec<String>> {
    let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
    Ok(lines(&read.await?.markdown))
}

/// The newest version that was kept because a program replaced the text.
async fn replaced(member: &Member, page: PageId) -> Result<VersionId> {
    let list = member.call("list_versions", &[&page]).get::<VersionList>();
    let versions = list.await?.items;
    let mut versions = versions.iter();
    let version = versions.find(|version| version.cause == VersionCause::BeforeReplace);
    Ok(version.context("nothing was kept")?.id)
}

/// Sends it again as long as somebody else is faster, as a person would.
async fn restore(member: &Member, page: PageId, version: VersionId) -> Result<RestoredVersion> {
    for round in 0..200 {
        let restore = member.call("restore_version", &[&page, &version]);
        match restore.get::<RestoredVersion>().await {
            Err(CallError::Refused(body)) if body.code == ApiErrorCode::PageBusy => {
                think(round).await?;
            }
            answer => return Ok(answer?),
        }
    }
    anyhow::bail!("somebody typed all the time")
}

/// What somebody has typed, by what they saw when they did.
#[derive(Debug, Default)]
struct Typed {
    before: Vec<String>,
    after: Vec<String>,
}

/// Types until the old text is there and has been for some lines.
async fn type_on(
    open: &mut PageClient,
    pause: Duration,
    typed_enough: &watch::Sender<bool>,
) -> Result<Typed> {
    let mut typed = Typed::default();
    while typed.after.len() < LINES {
        let line = format!("Line {}.", typed.before.len() + typed.after.len());
        let has_old_text = open.lines().iter().any(|line| line == "The plan");
        open.write(&line).await?;
        if has_old_text {
            typed.after.push(line);
        } else {
            typed.before.push(line);
        }
        typed_enough.send_replace(typed.before.len() >= LINES);
        open.listen(pause).await?;
    }
    open.saved().await?;
    Ok(typed)
}

#[tokio::test]
async fn an_old_version_comes_back_while_somebody_types() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.root);
    let owner = stage.member(&a.owner)?;
    let began = Instant::now();
    replace(&owner, page, "The plan\n\nEggs\n").await?;
    replace(&owner, page, "Something else\n").await?;
    // Long enough on this machine for the page to be read and changed between two lines, mostly.
    let pause = (began.elapsed() * 2).max(Duration::from_millis(100));
    let version = replaced(&owner, page).await?;

    let mut mia = PageClient::open(at(&stage, page), &a.member, Browser::new(1)?).await?;
    let mut adam = PageClient::open(at(&stage, page), &a.admin, Browser::new(2)?).await?;
    let (enough, mut is_enough) = watch::channel(false);
    let restoring = async {
        is_enough.wait_for(|enough| *enough).await?;
        restore(&owner, page, version).await
    };
    let typing = type_on(&mut mia, pause, &enough);
    let (typed, restored) = tokio::try_join!(typing, restoring)?;

    let now = read(&owner, page).await?;
    let on_page: BTreeSet<_> = now.iter().map(String::as_str).collect();
    assert_eq!(
        on_page.len(),
        now.len(),
        "something is there twice: {now:?}"
    );
    ensure!(!on_page.contains("Something else"), "{now:?}");
    for line in ["The plan", "Eggs"]
        .into_iter()
        .chain(typed.after.iter().map(String::as_str))
    {
        ensure!(on_page.contains(line), "{line} is not on the page: {now:?}");
    }
    // What was typed before is on the page if it came a moment too late for the version, or else in it.
    let kept = restored.kept.context("nothing was kept")?;
    let list = owner.call("list_versions", &[&page]).get::<VersionList>();
    let versions = list.await?.items.into_iter();
    let before = versions.filter(|version| version.cause == VersionCause::BeforeRestore);
    let before: Vec<_> = before.map(|version| version.id).collect();
    assert_eq!(before, [kept], "one, however often it began again");
    let kept = owner.call("read_version", &[&page, &kept]);
    let kept = lines(&kept.get::<VersionMarkdown>().await?.markdown);
    ensure!(kept.contains(&"Something else".to_owned()), "{kept:?}");
    for line in &typed.before {
        let is_somewhere = kept.contains(line) || on_page.contains(line.as_str());
        ensure!(is_somewhere, "{line} is lost: {kept:?}, {now:?}");
    }
    for tab in [&mut mia, &mut adam] {
        tab.until(|tab| tab.lines() == now).await?;
    }
    stage.end().await
}

/// Longer than a person pauses between two letters, on any machine, is what it takes to read and compare so many lines.
const MANY: usize = 3_000;

/// Somebody types on a large page without a pause, and it is restored with one request: they wait for that, for a moment, and
/// nothing that they type is lost.
#[tokio::test]
async fn a_large_page_comes_back_while_somebody_types_without_a_pause() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.root);
    let owner = stage.member(&a.owner)?;
    let many = |what: &str| -> String {
        let lines = (0..MANY).map(|number| format!("\n\n{what} {number}"));
        lines.collect()
    };
    replace(&owner, page, &format!("The plan{}", many("Step"))).await?;
    replace(&owner, page, &format!("Something else{}", many("Other"))).await?;
    let version = replaced(&owner, page).await?;

    let mut mia = PageClient::open(at(&stage, page), &a.member, Browser::new(1)?).await?;
    let (enough, mut is_enough) = watch::channel(false);
    let (restored, is_restored) = watch::channel(false);
    let typing = async {
        let mut typed = Vec::new();
        while !*is_restored.borrow() {
            let line = format!("Line {}.", typed.len());
            mia.write(&line).await?;
            typed.push(line);
            enough.send_replace(typed.len() >= LINES);
            // As often as a browser sends what is typed.
            mia.listen(Duration::from_millis(8)).await?;
        }
        mia.saved().await?;
        anyhow::Ok(typed)
    };
    let restoring = async {
        is_enough.wait_for(|enough| *enough).await?;
        let restore = owner.call("restore_version", &[&page, &version]);
        // Once. Whoever has to ask again and again while others type never gets there.
        let answer = restore.get::<RestoredVersion>().await?;
        restored.send_replace(true);
        anyhow::Ok(answer)
    };
    let (typed, answer) = tokio::try_join!(typing, restoring)?;

    let now = read(&owner, page).await?;
    ensure!(now.iter().any(|line| line == "The plan"), "it is not back");
    let old = now.iter().filter(|line| line.starts_with("Other ")).count();
    assert_eq!(old, 0, "of what was there before");
    let steps = now.iter().filter(|line| line.starts_with("Step ")).count();
    assert_eq!(steps, MANY);
    let kept = answer.kept.context("nothing was kept")?;
    let kept = owner.call("read_version", &[&page, &kept]);
    let kept = lines(&kept.get::<VersionMarkdown>().await?.markdown);
    for line in &typed {
        let is_somewhere = kept.contains(line) || now.contains(line);
        ensure!(is_somewhere, "{line} is lost");
    }
    mia.until(|tab| tab.lines() == now).await?;
    stage.end().await
}

/// The text, the version of what was there, and the line in the log: all of it is there, or the page is as it was.
#[tokio::test]
async fn a_server_that_is_killed_has_restored_all_of_it_or_nothing() -> Result<()> {
    let mut stage = Stage::new().await?;
    let page = stage.pages.child;
    let owner = stage.member(&stage.world.a.owner)?;
    replace(&owner, page, "The plan\n").await?;
    let mut restored = 0;
    gate::install_everywhere(&stage).await?;
    // At the first statement that the server makes from here on, then at the second, and so on, until it has answered
    // before the one at which it would be killed. It is killed then as well.
    for round in 0.. {
        ensure!(round < 60, "a restore makes no end of statements");
        let text = format!("Round {round}");
        replace(&owner, page, &text).await?;
        let version = plan(&owner, page).await?;
        settled(&stage, &[page]).await?;
        let restoring = owner.call("restore_version", &[&page, &version]);
        gate::close(&stage, "%", round).await?;
        let mut answer = pin!(restoring.get::<RestoredVersion>());
        let early = gate::kill_there_or_after(&mut stage, &mut answer).await?;
        let is_last = early.is_some();
        let answer = match early {
            Some(answer) => answer,
            None => answer.await,
        };
        stage.server = stage.server.settings().clone().start().await?;
        let now = read(&owner, page).await?;
        if now == ["The plan"] {
            restored += 1;
            let kept = "SELECT 1::text FROM page_revision WHERE page_id = $1::uuid AND cause = 'before_restore'
                           AND blocks::text LIKE '%' || $2 || '%'";
            let kept = stage.db.texts(kept, &[&page.0.to_string(), &text]).await?;
            assert_eq!(kept.len(), 1, "{text} was not kept");
        } else {
            assert_eq!(now, [text]);
            ensure!(answer.is_err(), "it was answered, and is lost: {answer:?}");
        }
        let logged = "SELECT 1::text FROM audit_log WHERE action = 'page_version_restored'";
        let logged = stage.db.texts(logged, &[]).await?;
        assert_eq!(logged.len(), restored, "round {round}");
        if is_last {
            break;
        }
    }
    // Otherwise it was only ever killed before it began.
    assert!(restored > 0);
    stage.end().await
}

/// The version with the plan and nothing else.
async fn plan(member: &Member, page: PageId) -> Result<VersionId> {
    let list = member.call("list_versions", &[&page]).get::<VersionList>();
    for version in list.await?.items {
        let read = member.call("read_version", &[&page, &version.id]);
        if lines(&read.get::<VersionMarkdown>().await?.markdown) == ["The plan"] {
            return Ok(version.id);
        }
    }
    anyhow::bail!("the plan is gone")
}
