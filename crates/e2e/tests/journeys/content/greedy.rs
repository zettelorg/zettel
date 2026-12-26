//! Somebody sends, reads and copies what takes the most memory, and others go on.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use futures_util::future::join_all;
use zettel_api::{
    ApiErrorCode, Block, DuplicatePage, DuplicatedPage, MarkdownBody, PageId, ParentRef,
    SubpageCopy, WIRE_LIMITS, WriteBody, WriteMarkdown, WrittenBody, WrittenMarkdown,
};
use zettel_e2e::{Member, Stage, refused, until};
use zettel_test_support::fixtures::Tree;

use super::as_in_the_image;
use crate::typing::measure::memory;

/// What the server may have at most, in MiB. Most of it is for the pages that are still open.
const MOST: usize = 950;
/// What reading and copying may add to that.
const MOST_MORE: usize = 400;

/// How long somebody waits at most who only reads a short page. Tests run on machines that do other things too.
const SOON: Duration = Duration::from_secs(5);

/// The most memory that the server has had, in MiB.
fn peak(stage: &Stage) -> Result<usize> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", stage.server.id()?))?;
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let kib = line.context("no memory")?.trim().trim_end_matches(" kB");
    Ok(kib.parse::<usize>()? / 1024)
}

async fn append(member: &Member, page: PageId, markdown: &str) -> Result<Option<ApiErrorCode>> {
    let markdown = markdown.to_owned();
    let write = member.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::Append { markdown });
    let written = write.get::<WrittenMarkdown>().await;
    Ok(match written {
        Ok(_) => None,
        Err(_) => Some(refused(written)?),
    })
}

async fn copy(member: &Member, page: PageId) -> Result<Option<ApiErrorCode>> {
    let subpages = SubpageCopy::All;
    let copy = member.call("duplicate_page", &[&page]);
    let copied = copy.body(&DuplicatePage { subpages });
    let copied = copied.get::<DuplicatedPage>().await;
    Ok(match copied {
        Ok(_) => None,
        Err(_) => Some(refused(copied)?),
    })
}

/// Every second letter bold: each is a thing of its own.
fn letters(count: usize) -> Result<Vec<Block>> {
    let text = (0..count).map(|it| match it % 2 {
        0 => r#"{"type":"text","text":"a","marks":[]}"#,
        _ => r#"{"type":"text","text":"a","marks":[{"type":"bold"}]}"#,
    });
    let text = text.collect::<Vec<_>>().join(",");
    let block = format!(r#"[{{"indent":0,"content":{{"type":"paragraph","text":[{text}]}}}}]"#);
    Ok(serde_json::from_str(&block)?)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_person_does_not_take_the_memory_of_all_others() -> Result<()> {
    let stage = as_in_the_image().await?;
    let a = &stage.world.a;
    let (greedy, other, quiet) = (
        stage.member(&a.member)?,
        stage.member(&a.admin)?,
        stage.member(&a.owner)?,
    );
    let tree = Tree::new(&stage.db, a);
    let top = tree.page(stage.pages.team.top(), "Archive").await?;
    let page = async |title| {
        let parent = ParentRef::Page { page_id: top };
        tree.page(parent, title).await
    };

    // 300 KB, which would be 100,000 blocks. And some that no parser should begin with.
    let log = page("Log").await?;
    for markdown in ["a\n\n".repeat(99_999), "a*".repeat(4 << 20)] {
        let markdown = markdown.get(..markdown.len() - 1000).context("short")?;
        let told = append(&greedy, log, markdown).await?;
        assert_eq!(told, Some(ApiErrorCode::PayloadTooLarge));
    }
    let bold = page("Letters").await?;
    let blocks = letters(120_000)?;
    for _ in 0..2 {
        let write = greedy.call("write_page_blocks", &[&bold]);
        let write = write.body(&WriteBody::Append {
            blocks: blocks.clone(),
        });
        let told = refused(write.get::<WrittenBody>().await)?;
        assert_eq!(told, ApiErrorCode::PayloadTooLarge);
    }

    // As large as pages can be.
    let full = "a\n\n".repeat(WIRE_LIMITS.page_blocks);
    let mut books = Vec::new();
    for title in ["One", "Two"] {
        let book = page(title).await?;
        // On a machine that does other things, what is made of the page before takes a while.
        until("the page is written", async || {
            let told = append(&greedy, book, &full).await?;
            ensure!(
                matches!(told, None | Some(ApiErrorCode::PageBusy)),
                "{told:?}"
            );
            Ok(told.is_none())
        })
        .await?;
        books.push(book);
    }
    // What is made of a page after it was changed takes memory as well.
    let behind = "SELECT 1::text FROM page_doc d LEFT JOIN page_projection p USING (page_id)
                   WHERE d.page_id = ANY(string_to_array($1, ' ')::uuid[]) AND p.page_id IS NULL";
    let ids: Vec<_> = books.iter().map(|book| book.0.to_string()).collect();
    until("the pages are settled", async || {
        let rows = stage.db.texts(behind, &[&ids.join(" ")]).await?;
        Ok(rows.is_empty())
    })
    .await?;
    let before = memory(&stage)?;
    let over = tokio::sync::watch::Sender::new(false);
    let quietly = async {
        let mut slowest = Duration::ZERO;
        while !*over.borrow() {
            let before = Instant::now();
            let read = quiet.call("read_page", &[&stage.pages.root]);
            read.get::<MarkdownBody>().await?;
            slowest = slowest.max(before.elapsed());
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::Ok(slowest)
    };
    let greedily = async {
        let reads = books.iter().cycle().take(8).enumerate();
        let reads = reads.map(async |(number, book)| {
            let who = if number % 2 == 0 { &greedy } else { &other };
            let read = who.call("read_page", &[book]).get::<MarkdownBody>().await;
            Ok(match read {
                Ok(_) => None,
                Err(_) => Some(refused(read)?),
            })
        });
        let copies = [copy(&greedy, top), copy(&greedy, top), copy(&other, top)];
        let told: (Vec<Result<_>>, Vec<Result<_>>) =
            tokio::join!(join_all(reads), join_all(copies));
        over.send_replace(true);
        told
    };
    let (slowest, (reads, copies)) = tokio::join!(quietly, greedily);
    // Whoever has to wait too long is told to come back, and that it is too much if it takes too long.
    let come_back = [ApiErrorCode::PageBusy, ApiErrorCode::RateLimited];
    for told in reads {
        let told = told?;
        ensure!(
            told.is_none_or(|code| come_back.contains(&code)),
            "{told:?}"
        );
    }
    for told in copies {
        let told = told?;
        let is_expected = |code| code == ApiErrorCode::Conflict || come_back.contains(&code);
        ensure!(told.is_none_or(is_expected), "{told:?}");
    }
    let (slowest, peak) = (slowest?, peak(&stage)?);
    println!("a short page took {slowest:?} at most, {before} MiB became {peak}");
    ensure!(slowest < SOON, "a short page took {slowest:?}");
    ensure!(
        peak < MOST && peak < before + MOST_MORE,
        "{before} MiB became {peak}"
    );
    stage.end().await
}
