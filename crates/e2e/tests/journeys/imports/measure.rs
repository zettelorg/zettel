//! How long an import takes, how much memory the server needs for it, and how long others wait meanwhile. Run
//! by hand, with programs from a release build:
//!
//! ```text
//! ZETTEL_IMPORT_NOTES=5000 cargo nextest run --release -p zettel-e2e --run-ignored only --no-capture imports::measure
//! ```

use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use zettel_api::{ImportId, ImportStatus, ParentRef};
use zettel_e2e::{Member, Stage};
use zettel_test_support::page_client::Address;
use zettel_test_support::trilium::{TriliumNote, export};
use zettel_test_support::{AS_LONG_AS_IT_TAKES, Browser, PageClient, Seen, until_within};

use super::{start, status, upload};

/// Two pictures for five notes, of 200 KB each.
fn collection(count: usize) -> Vec<TriliumNote> {
    let text = "<p>Some words that somebody has written down, <strong>long ago</strong> and for no \
                reason.</p><ul><li>one</li><li>two</li></ul>";
    let note = |number: usize| {
        let next = (number * 7 + 1) % count;
        let mut html = format!(
            "{}<p><a href=\"{{note:note{next:08}}}\">see</a></p>",
            text.repeat(10)
        );
        let note = |html: &str| {
            TriliumNote::text(&format!("note{number:08}"), &format!("Note {number}"), html)
                .label("travel")
        };
        if number % 5 > 1 {
            return note(&html);
        }
        html.push_str(&format!("<p><img src=\"{{file:file{number:08}}}\"></p>"));
        let numbers = (u32::try_from(number).unwrap_or_default()..).step_by(7919);
        let picture = numbers.flat_map(u32::to_le_bytes).take(200_000);
        let picture: Vec<u8> = b"\x89PNG\r\n\x1a\n"
            .iter()
            .copied()
            .chain(picture)
            .collect();
        note(&html).attach(&format!("file{number:08}"), "photo.png", "image", &picture)
    };
    let mut folders = Vec::new();
    for first in (0..count).step_by(20) {
        let below = (first + 1..count.min(first + 20)).map(note);
        folders.push(note(first).children(below));
    }
    folders
}

/// The memory of the server in MiB: the most that it ever had, or what it has now.
fn memory(stage: &Stage, which: &str) -> Result<usize> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", stage.server.id()?))?;
    let line = status.lines().find_map(|line| line.strip_prefix(which));
    let kib = line.context("no memory")?.trim().trim_end_matches(" kB");
    Ok(kib.parse::<usize>()? / 1024)
}

fn show(what: &str, mut times: Vec<Duration>) -> Result<()> {
    times.sort_unstable();
    let at = |percent: usize| times[(times.len() * percent / 100).min(times.len() - 1)];
    let (p50, p95, most) = (at(50), at(95), at(100));
    let count = times.len();
    let mut out = std::io::stdout();
    writeln!(
        out,
        "  {what:<24} p50 {p50:>8.1?}  p95 {p95:>8.1?}  most {most:>8.1?}  of {count}"
    )?;
    Ok(())
}

/// Types a line and makes a page every now and then until `import` is done, or for five seconds without one.
async fn work_beside(stage: &Stage, owner: &Member, import: Option<ImportId>) -> Result<()> {
    let at = Address {
        server: stage.server.settings().address(),
        workspace: stage.world.a.id,
        page: stage.pages.root,
    };
    let client = if import.is_some() { 1 } else { 2 };
    let mut tab = PageClient::open(at, &stage.world.a.member, Browser::new(client)?).await?;
    tab.write("Beside").await?;
    let admin = stage.member(&stage.world.a.admin)?;
    let (mut typed, mut made, mut read) = (Vec::new(), Vec::new(), Vec::new());
    let begun = Instant::now();
    loop {
        let before = Instant::now();
        tab.browser.type_into_first("a")?;
        tab.send_all().await?;
        tab.saved().await?;
        typed.push(before.elapsed());
        let before = Instant::now();
        admin
            .write_page(
                ParentRef::Page {
                    page_id: stage.pages.child,
                },
                "Beside",
            )
            .await?;
        made.push(before.elapsed());
        let before = Instant::now();
        let is_over = match import {
            None => begun.elapsed() > Duration::from_secs(5),
            Some(import) => {
                let status = status(owner, import).await?;
                let is_running = matches!(status, ImportStatus::Running { .. });
                let is_done = matches!(status, ImportStatus::Done { .. });
                ensure!(is_running || is_done, "{status:?}");
                is_done
            }
        };
        if import.is_some() {
            read.push(before.elapsed());
        }
        if is_over {
            break;
        }
        tab.listen(Duration::from_millis(50)).await?;
    }
    show("a letter is saved", typed)?;
    show("a page is made", made)?;
    match read.is_empty() {
        true => Ok(()),
        false => show("the import is shown", read),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "prints timings"]
async fn how_long_an_import_takes_and_others_wait() -> Result<()> {
    let count = std::env::var("ZETTEL_IMPORT_NOTES").map_or(Ok(1_000), |count| count.parse())?;
    let stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let zip = export(&collection(count))?;
    println!(
        "{count} notes, {} MiB, the server has {} MiB",
        zip.len() >> 20,
        memory(&stage, "VmRSS:")?
    );
    println!("without an import");
    work_beside(&stage, &owner, None).await?;
    let begun = Instant::now();
    let import = upload(&owner, zip).await?;
    println!(
        "uploaded in {:?}, most {} MiB",
        begun.elapsed(),
        memory(&stage, "VmHWM:")?
    );
    let begun = Instant::now();
    let often = Duration::from_millis(20);
    until_within("it is analysed", AS_LONG_AS_IT_TAKES, often, async || {
        let status = status(&owner, import).await?;
        Ok(if matches!(status, ImportStatus::Ready { .. }) {
            Seen::Yes(())
        } else {
            Seen::NotYet(format!("{status:?}"))
        })
    })
    .await?;
    println!(
        "analysed in {:?}, most {} MiB",
        begun.elapsed(),
        memory(&stage, "VmHWM:")?
    );
    let begun = Instant::now();
    start(&owner, import, stage.pages.team.top()).await?;
    println!("started in {:?}", begun.elapsed());
    work_beside(&stage, &owner, Some(import)).await?;
    println!(
        "done in {:?}, most {} MiB",
        begun.elapsed(),
        memory(&stage, "VmHWM:")?
    );
    stage.end().await
}
