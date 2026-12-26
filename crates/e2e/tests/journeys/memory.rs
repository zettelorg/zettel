//! A small server, accounts that take whatever they can get, and people who only want to write.
//!
//! The short one runs everywhere. The long one gives the server a group of its own with 1 GiB, as a container has,
//! so that the system kills it when it takes more. It is run by hand, with programs from a release build:
//!
//! ```text
//! mise run test:memory
//! ```

use std::io::Write as _;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use futures_util::future::try_join_all;
use tokio::runtime::Handle;
use zettel_api::{PageId, WorkspaceRole};
use zettel_e2e::{Settings, Stage};
use zettel_test_support::fixtures::{Actor, Tree};
use zettel_test_support::page_client::{Address, Gone, connect};
use zettel_test_support::{Browser, PageClient, TestDb};

/// So many pages of their own that each of the greedy has.
const PAGES: usize = 10;

fn at(stage: &Stage, page: PageId) -> Address {
    Address {
        server: stage.server.settings().address(),
        workspace: stage.world.a.id,
        page,
    }
}

/// All of them come from one address, as behind a proxy.
fn settings(db: &TestDb) -> Result<Settings> {
    let settings = Settings::new(&db.url())?.set("ZETTEL_TRUSTED_PROXIES", "127.0.0.1/32");
    // As in the image.
    Ok(settings
        .set("MALLOC_ARENA_MAX", "2")
        .set("MALLOC_MMAP_THRESHOLD_", "131072"))
}

/// What the kernel says of the server's memory, in MiB: now, or at most until now.
fn memory(stage: &Stage, line: &str) -> Result<usize> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", stage.server.id()?))?;
    let found = status.lines().find_map(|status| status.strip_prefix(line));
    let kib = found.context("no memory")?.trim().trim_end_matches(" kB");
    Ok(kib.parse::<usize>()? / 1024)
}

/// Lines of one letter take most memory for each byte that is sent.
static PASTED: [&str; 2_000] = ["x"; 2_000];

/// Opens one page after the other and pastes into each until the server has had enough. Then again.
async fn paste(stage: &Stage, who: &Actor, pages: &[PageId], until: Instant) -> Result<()> {
    let mut open = Vec::new();
    let mut client = 1;
    for page in pages.iter().cycle() {
        if Instant::now() > until {
            break;
        }
        client += 1;
        let tab = PageClient::join(at(stage, *page), who, Browser::new(client)?).await;
        // It is refused before there is a socket when there are too many.
        let Ok(mut tab) = tab else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        for _ in 0..10 {
            tab.listen(Duration::from_millis(100)).await?;
            if tab.gone.is_some() || Instant::now() > until {
                break;
            }
            if tab.level().is_some() {
                tab.browser.paste(&PASTED)?;
                let _ = tab.send_all().await;
            }
        }
        open.push(tab);
        // As many as they may have, and then others.
        if open.len() > PAGES {
            open.remove(0);
        }
    }
    Ok(())
}

/// Asks for a page in as many tabs as possible, and reads none of them.
async fn read_nothing(stage: &Stage, who: &Actor, pages: &[PageId], until: Instant) -> Result<()> {
    let mut client = 5_000;
    while Instant::now() < until {
        let mut tabs = Vec::new();
        for page in pages.iter().cycle().take(40) {
            client += 1;
            let Ok(mut stream) = connect(at(stage, *page), who, 4 << 10).await? else {
                break;
            };
            let join = Browser::new(client)?.join()?;
            let _ = futures_util::SinkExt::send(&mut stream, join.into()).await;
            tabs.push(stream);
        }
        tokio::time::sleep(Duration::from_secs(6)).await;
    }
    Ok(())
}

/// One in four reads nothing of what the one before has pasted.
fn attack(
    stage: &Stage,
    attackers: &[(Actor, Vec<PageId>)],
    number: usize,
    until: Instant,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (who, pages) = &attackers[number];
    // Their connections can end in any way.
    let ended = if number % 4 == 3 {
        runtime.block_on(read_nothing(stage, who, &attackers[number - 1].1, until))
    } else {
        runtime.block_on(paste(stage, who, pages, until))
    };
    if let Err(error) = ended {
        writeln!(std::io::stdout(), "  one of the greedy: {error:#}")?;
    }
    Ok(())
}

/// What somebody honest found.
#[derive(Debug, Default)]
struct Found {
    /// Until a line was saved, or a page was open.
    took: Vec<Duration>,
    /// So often they were told to come again.
    closed: usize,
}

/// Writes line after line, and comes back when closed, as a browser does.
async fn write(stage: &Stage, who: &Actor, page: PageId, until: Instant) -> Result<Found> {
    let mut found = Found::default();
    let mut browser = Browser::new(1)?;
    let mut lines = 0;
    while Instant::now() < until {
        let mut tab = PageClient::join(at(stage, page), who, browser).await?;
        while tab.gone.is_none() && Instant::now() < until {
            tab.until(|tab| tab.gone.is_some() || tab.level().is_some())
                .await?;
            let before = Instant::now();
            tab.browser.type_line(&format!("line {lines}"))?;
            lines += 1;
            let _ = tab.send_all().await;
            tab.until(|tab| tab.gone.is_some() || tab.browser.unsettled() == 0)
                .await?;
            found.took.push(before.elapsed());
            tab.listen(Duration::from_millis(150)).await?;
        }
        found.closed += usize::from(tab.gone.is_some());
        browser = tab.browser;
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    // Nothing of it is lost, whatever happened.
    let mut tab = PageClient::open(at(stage, page), who, browser).await?;
    tab.saved().await?;
    ensure!(
        tab.lines().len() == lines,
        "{} of {lines}",
        tab.lines().len()
    );
    Ok(found)
}

/// Opens pages, one after the other, and reads them.
async fn browse(stage: &Stage, who: &Actor, pages: &[PageId], until: Instant) -> Result<Found> {
    let mut found = Found::default();
    let mut client = 9_000;
    for page in pages.iter().cycle() {
        if Instant::now() > until {
            break;
        }
        client += 1;
        let before = Instant::now();
        let mut tab = PageClient::join(at(stage, *page), who, Browser::new(client)?).await?;
        tab.until(|tab| tab.gone.is_some() || tab.level().is_some())
            .await?;
        match tab.gone {
            None => found.took.push(before.elapsed()),
            Some(Gone::Closed(_) | Gone::Lost) => found.closed += 1,
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(found)
}

fn show(what: &str, found: &mut Found) -> Result<Duration> {
    found.took.sort_unstable();
    let at = |percent: usize| found.took.get(found.took.len() * percent / 100).copied();
    let (p50, p95) = (at(50).context("nothing")?, at(95).context("nothing")?);
    let (times, closed) = (found.took.len(), found.closed);
    let mut out = std::io::stdout();
    writeln!(
        out,
        "  {what:<10} {times:>5} times, closed {closed:>3}, p50 {p50:>8.1?}, p95 {p95:>8.1?}"
    )?;
    Ok(p95)
}

struct Outcome {
    /// The most memory that the server ever took, in MiB.
    most: usize,
    /// How long all but one in twenty of those waited at most who write or open pages.
    slowest: Duration,
}

async fn everybody(
    settings: &Settings,
    db: TestDb,
    greedy: usize,
    time: Duration,
) -> Result<Outcome> {
    let mut stage = Stage::with(db, settings).await?;
    let a = &stage.world.a;
    let tree = Tree::new(&stage.db, a);
    let mut attackers = Vec::new();
    for number in 0..greedy {
        let name = format!("Greedy {number}");
        let person = a.person(&stage.db, &name, WorkspaceRole::Member);
        let mut pages = Vec::new();
        for page in 0..PAGES {
            let title = format!("{number}-{page}");
            pages.push(tree.page(stage.pages.team.top(), &title).await?);
        }
        attackers.push((person.await?, pages));
    }
    let mut honest = Vec::new();
    for number in 0..4 {
        let title = format!("Honest {number}");
        let person = a.person(&stage.db, &title, WorkspaceRole::Member);
        let page = tree.page(stage.pages.team.top(), &title).await?;
        honest.push((person.await?, page));
    }
    let until = Instant::now() + time;
    let own: Vec<_> = honest.iter().map(|(_, page)| *page).collect();
    let writing = honest
        .iter()
        .map(|(who, page)| write(&stage, who, *page, until));
    let people =
        async { tokio::join!(try_join_all(writing), browse(&stage, &a.admin, &own, until)) };
    // Each of the greedy has a thread, so that nobody honest waits because the others keep this program busy.
    let (written, read) = tokio::task::block_in_place(|| {
        thread::scope(|scope| {
            for number in 0..attackers.len() {
                let (stage, attackers) = (&stage, &attackers);
                scope.spawn(move || attack(stage, attackers, number, until));
            }
            Handle::current().block_on(people)
        })
    });
    let most = memory(&stage, "VmHWM:")?;
    writeln!(
        std::io::stdout(),
        "  {greedy} greedy accounts for {time:?}: at most {most} MiB"
    )?;
    let mut writers = Found::default();
    for one in written? {
        writers.took.extend(one.took);
        writers.closed += one.closed;
    }
    let mut readers = read?;
    let write = show("writing", &mut writers)?;
    let slowest = write.max(show("opening", &mut readers)?);
    ensure!(
        writers.closed + readers.closed == 0,
        "somebody honest was sent away"
    );
    stage.server.terminate()?;
    ensure!(stage.server.ends().await?.success());
    stage.db.close().await?;
    Ok(Outcome { most, slowest })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_server_stays_small_whoever_takes_what() -> Result<()> {
    let db = TestDb::new().await?;
    let settings = settings(&db)?.set("ZETTEL_MEMORY", "400MiB");
    // How long anybody waits is up to the machine that this runs on. The long one looks at that.
    let Outcome { most, .. } = everybody(&settings, db, 4, Duration::from_secs(8)).await?;
    ensure!(most < 400, "{most} MiB");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "takes minutes, and needs systemd"]
async fn a_server_with_a_gigabyte_survives_any_number_of_accounts() -> Result<()> {
    let seconds =
        std::env::var("ZETTEL_MEMORY_SECONDS").map_or(Ok(60), |seconds| seconds.parse())?;
    for greedy in [4, 12, 40] {
        let db = TestDb::new().await?;
        // It finds out by itself what it has.
        let settings = settings(&db)?.limit_to(1024);
        let time = Duration::from_secs(seconds);
        let Outcome { slowest, .. } = everybody(&settings, db, greedy, time).await?;
        ensure!(slowest < Duration::from_secs(2), "{slowest:?}");
    }
    Ok(())
}
