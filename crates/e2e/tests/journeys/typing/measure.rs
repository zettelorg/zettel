//! How long it takes until somebody else sees a letter, and until its author hears that it is saved. Run by
//! hand, with programs from a release build:
//!
//! ```text
//! cargo build --release -p zettel-server --bin zettel
//! ZETTEL_E2E_PROGRAMS=$PWD/target/release ZETTEL_TYPING_PAGES=30 \
//!     cargo nextest run --release -p zettel-e2e --run-ignored only --no-capture measure
//! ```
//!
//! The Postgres of the tests does not wait for its disk. Name another one in `ZETTEL_TEST_DATABASE_URL` to
//! see what a slow one does.

use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use futures_util::future::try_join_all;
use zettel_api::{PageId, WorkspaceRole};
use zettel_e2e::{Settings, Stage};
use zettel_test_support::fixtures::{Actor, Tree};
use zettel_test_support::{Browser, PageClient, TestDb};

use super::at;

/// Eight edits in a second, as somebody types whose browser collects for 40 ms.
const BETWEEN: Duration = Duration::from_millis(125);
const EDITS: usize = 80;

fn number(name: &str, usual: usize) -> Result<usize> {
    std::env::var(name).map_or(Ok(usual), |number| Ok(number.parse()?))
}

fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    sorted[(sorted.len() * percent / 100).min(sorted.len() - 1)]
}

pub(crate) fn show(what: &str, mut times: Vec<Duration>) -> Result<()> {
    times.sort_unstable();
    let [p50, p95, p99] = [50, 95, 99].map(|percent| percentile(&times, percent));
    let mut out = std::io::stdout();
    writeln!(
        out,
        "  {what:<22} p50 {p50:>8.1?}  p95 {p95:>8.1?}  p99 {p99:>8.1?}"
    )?;
    Ok(())
}

/// One page with somebody who types and somebody who reads. Returns how long each edit took to the reader,
/// and to being confirmed.
async fn one_page(
    mut writer: PageClient,
    mut reader: PageClient,
    delay: Duration,
) -> Result<(Vec<Duration>, Vec<Duration>)> {
    let begin = tokio::time::Instant::now() + delay;
    let (sent, all_sent) = tokio::sync::watch::channel(Vec::<Instant>::new());
    let writing = async {
        let mut confirmed = Vec::new();
        for edit in 0..EDITS {
            let next = begin + BETWEEN * u32::try_from(edit)?;
            writer.listen(next - tokio::time::Instant::now()).await?;
            writer.browser.type_into_first("a")?;
            let now = Instant::now();
            sent.send_modify(|sent| sent.push(now));
            writer.send_all().await?;
            writer.saved().await?;
            confirmed.push(now.elapsed());
        }
        anyhow::Ok(confirmed)
    };
    let reading = async {
        let mut seen = Vec::new();
        let before = reader.browser.entries;
        for edit in 0..EDITS {
            reader
                .until(|reader| reader.browser.entries > before + edit)
                .await?;
            seen.push(all_sent.borrow()[edit].elapsed());
        }
        anyhow::Ok(seen)
    };
    let (confirmed, seen) = tokio::try_join!(writing, reading)?;
    Ok((seen, confirmed))
}

/// All of them come from one address, as behind a proxy.
async fn stage() -> Result<Stage> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?.set("ZETTEL_TRUSTED_PROXIES", "127.0.0.1/32");
    Stage::with(db, &settings).await
}

/// So many people in the workspace.
async fn people(stage: &Stage, count: usize) -> Result<Vec<Actor>> {
    let mut people = Vec::new();
    for person in 0..count {
        let name = format!("Person {person}");
        let person = stage
            .world
            .a
            .person(&stage.db, &name, WorkspaceRole::Member);
        people.push(person.await?);
    }
    Ok(people)
}

/// The memory of the server in MiB.
pub(crate) fn memory(stage: &Stage) -> Result<usize> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", stage.server.id()?))?;
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
    let kib = line.context("no memory")?.trim().trim_end_matches(" kB");
    Ok(kib.parse::<usize>()? / 1024)
}

/// Everybody is on a page, the server is killed, and all of them come back with something typed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "prints timings"]
async fn how_long_it_takes_until_everybody_is_back() -> Result<()> {
    let count = number("ZETTEL_TYPING_PEOPLE", 300)?;
    let mut stage = stage().await?;
    let people = people(&stage, count).await?;
    let pages = [stage.pages.root, stage.pages.child, stage.pages.extended];
    let place = |stage: &Stage, number: usize| at(stage, pages[number % pages.len()]);
    let open = people.iter().enumerate().map(async |(number, person)| {
        let browser = Browser::new(u32::try_from(number)? + 1)?;
        let mut open = PageClient::open(place(&stage, number), person, browser).await?;
        open.write("before").await?;
        open.saved().await?;
        open.browser.type_line("in the last moment")?;
        anyhow::Ok(open.browser)
    });
    let begin = Instant::now();
    let browsers = try_join_all(open).await?;
    println!(
        "{count} people came in {:?}, {} MiB",
        begin.elapsed(),
        memory(&stage)?
    );
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let begin = Instant::now();
    let back = browsers.into_iter().zip(&people).enumerate();
    let back = back.map(async |(number, (browser, person))| {
        let begin = Instant::now();
        let mut open = PageClient::open(place(&stage, number), person, browser).await?;
        let opened = begin.elapsed();
        open.saved().await?;
        anyhow::Ok(((opened, begin.elapsed()), open))
    });
    let back = try_join_all(back).await?;
    println!(
        "  all are back and saved after {:?}, {} MiB",
        begin.elapsed(),
        memory(&stage)?
    );
    let (times, open): (Vec<_>, Vec<_>) = back.into_iter().unzip();
    let (opened, saved) = times.into_iter().unzip();
    show("may type", opened)?;
    show("is saved", saved)?;
    drop(open);
    stage.end().await
}

/// A page of so many MiB, which fifty people open at once while somebody types on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "prints timings"]
async fn how_long_a_large_page_takes() -> Result<()> {
    let mib = number("ZETTEL_TYPING_MIB", 6)?;
    let mut stage = stage().await?;
    let people = people(&stage, 50).await?;
    let page = at(&stage, stage.pages.root);
    let mut writer = PageClient::open(page, &stage.world.a.owner, Browser::new(1)?).await?;
    println!("{} MiB before", memory(&stage)?);
    // Lines of 200 letters, as a long text has.
    for _ in 0..8 * mib {
        for line in 0..600 {
            writer.browser.type_line(&format!("{line:0>200}"))?;
        }
        writer.send_all().await?;
        writer.saved().await?;
    }
    println!("{} MiB with a page of {mib} MiB", memory(&stage)?);
    drop(writer);
    let settings = stage.server.settings().clone();
    std::mem::replace(&mut stage.server, settings.spawn()?)
        .stop()
        .await?;
    stage.server.says("listening").await?;
    println!("{} MiB after a restart", memory(&stage)?);
    let mut writer = PageClient::open(page, &stage.world.a.owner, Browser::new(2)?).await?;
    println!("{} MiB with that page loaded", memory(&stage)?);
    let begin = Instant::now();
    let opening = people.iter().enumerate().map(async |(number, person)| {
        let browser = Browser::new(u32::try_from(number)? + 3)?;
        let mut open = PageClient::join(page, person, browser).await?;
        // Only the time of the server: the browser would take longer to read it.
        open.skip_to_ready().await?;
        anyhow::Ok((begin.elapsed(), open))
    });
    let typing = async {
        let mut slowest = Vec::new();
        for _ in 0..30 {
            let begin = Instant::now();
            writer.browser.type_line("in between")?;
            writer.send_all().await?;
            writer.saved().await?;
            slowest.push(begin.elapsed());
            tokio::time::sleep(BETWEEN).await;
        }
        anyhow::Ok(slowest)
    };
    let (opened, typed) = tokio::try_join!(try_join_all(opening), typing)?;
    let (opened, open): (Vec<_>, Vec<_>) = opened.into_iter().unzip();
    show("the page is there", opened)?;
    show("who types is told", typed)?;
    println!("{} MiB with 50 people on it", memory(&stage)?);
    drop(open);
    stage.end().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "prints timings"]
async fn how_long_a_letter_takes() -> Result<()> {
    let pages = number("ZETTEL_TYPING_PAGES", 30)?;
    let stage = stage().await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let people = people(&stage, 2 * pages / 50 + 1).await?;
    let mut ids: Vec<PageId> = Vec::new();
    for page in 0..pages {
        let top = stage.pages.team.top();
        ids.push(tree.page(top, &page.to_string()).await?);
    }
    let open = ids.iter().enumerate().map(async |(number, page)| {
        let actor = |tab: usize| &people[tab / 50];
        let client = u32::try_from(2 * number + 1)?;
        let mut writer =
            PageClient::open(at(&stage, *page), actor(2 * number), Browser::new(client)?).await?;
        writer.write("Once upon a time").await?;
        writer.saved().await?;
        let browser = Browser::new(client + 1)?;
        let reader = PageClient::open(at(&stage, *page), actor(2 * number + 1), browser);
        anyhow::Ok((writer, reader.await?))
    });
    let begin = Instant::now();
    let open = try_join_all(open).await?;
    println!(
        "{pages} pages, {} sockets opened in {:?}",
        2 * pages,
        begin.elapsed()
    );
    let begin = Instant::now();
    let typing = open
        .into_iter()
        .enumerate()
        .map(|(number, (writer, reader))| {
            let delay = BETWEEN * u32::try_from(number * 7 % 125).unwrap_or(0) / 125;
            one_page(writer, reader, delay)
        });
    let times = try_join_all(typing).await?;
    let took = begin.elapsed();
    let (seen, confirmed): (Vec<_>, Vec<_>) = times.into_iter().unzip();
    let seen: Vec<_> = seen.into_iter().flatten().collect();
    ensure!(
        seen.len() == pages * EDITS,
        "somebody has not seen everything"
    );
    let commits =
        "SELECT xact_commit::text FROM pg_stat_database WHERE datname = current_database()";
    let commits = stage.db.texts(commits, &[]).await?;
    println!(
        "  in {took:.1?}, commits so far {}",
        commits[0].as_deref().context("no count")?
    );
    show("somebody else sees it", seen)?;
    show(
        "its author is told",
        confirmed.into_iter().flatten().collect(),
    )?;
    stage.end().await
}
