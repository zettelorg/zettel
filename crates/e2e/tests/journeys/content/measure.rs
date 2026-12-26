//! How long a program waits for the text of a page, and for a change of it. Run by hand, with programs from a
//! release build:
//!
//! ```text
//! cargo nextest run --release -p zettel-e2e --run-ignored only --no-capture content::measure
//! ```

use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use futures_util::future::try_join_all;
use zettel_api::{
    DuplicatePage, DuplicatedPage, MarkdownBody, PageBody, PageId, ParentRef, SubpageCopy,
    TextExchange, WriteMarkdown, WrittenMarkdown,
};
use zettel_e2e::{Member, Settings, Stage, until};
use zettel_test_support::fixtures::{Bodies, Tree, paragraph};
use zettel_test_support::{Browser, PageClient, TestDb};

use super::at;
use crate::typing::measure::{memory, show};

const TIMES: usize = 100;

/// So many paragraphs of some 15 words each.
fn text(blocks: usize) -> String {
    let words = "the quarterly review of the garden covers beans, peas and everything that grew";
    let paragraphs = (0..blocks).map(|number| format!("Paragraph {number}: {words}\n\n"));
    paragraphs.collect()
}

async fn times(mut one: impl AsyncFnMut(usize) -> Result<()>) -> Result<Vec<Duration>> {
    let mut times = Vec::new();
    for number in 0..TIMES {
        let before = Instant::now();
        one(number).await?;
        times.push(before.elapsed());
    }
    Ok(times)
}

async fn exchange(member: &Member, page: PageId, number: usize) -> Result<()> {
    let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
    let version = read.await?.version;
    exchange_at(member, page, number, version).await
}

async fn exchange_at(
    member: &Member,
    page: PageId,
    number: usize,
    expected: zettel_api::MarkdownVersion,
) -> Result<()> {
    let piece = TextExchange {
        old: format!("Paragraph {number}:"),
        new: format!("Section {number}:"),
    };
    let pieces = vec![piece];
    let exchange = WriteMarkdown::Exchange { pieces, expected };
    let write = member.call("write_page", &[&page]).body(&exchange);
    write.get::<WrittenMarkdown>().await?;
    Ok(())
}

async fn write(member: &Member, page: PageId, markdown: String) -> Result<()> {
    let write = member.call("write_page", &[&page]);
    let write = write.body(&WriteMarkdown::Append { markdown });
    write.get::<WrittenMarkdown>().await?;
    Ok(())
}

async fn settled(stage: &Stage, page: PageId) -> Result<()> {
    let behind = "SELECT 1::text FROM page_doc d LEFT JOIN page_projection p USING (page_id)
                   WHERE d.page_id = $1::uuid AND p.seq IS DISTINCT FROM GREATEST(d.snapshot_seq, (
                         SELECT max(seq) FROM page_doc_update u WHERE u.page_id = d.page_id))";
    until("the page is settled", async || {
        Ok(stage
            .db
            .texts(behind, &[&page.0.to_string()])
            .await?
            .is_empty())
    })
    .await
}

/// A server that gives memory back as the one in the container image does.
async fn as_in_the_image() -> Result<Stage> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?.set("MALLOC_MMAP_THRESHOLD_", "131072");
    Stage::with(db, &settings).await
}

#[tokio::test]
#[ignore = "takes a while, and says something only with a release build"]
async fn reading_and_changing_a_page_of_2000_blocks() -> Result<()> {
    let stage = as_in_the_image().await?;
    let (a, page) = (&stage.world.a, stage.pages.root);
    let member = stage.member(&a.member)?;
    write(&member, page, text(2_000)).await?;
    settled(&stage, page).await?;
    let markdown = async |_| {
        let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
        ensure!(read.await?.markdown.len() > 100_000);
        Ok(())
    };
    let blocks = async |_| {
        let read = member.call("get_page_blocks", &[&page]).get::<PageBody>();
        ensure!(read.await?.blocks.len() == 2_000);
        Ok(())
    };
    show("read, settled", times(markdown).await?)?;
    show("blocks, settled", times(blocks).await?)?;
    show(
        "read and exchange",
        times(async |it| exchange(&member, page, it).await).await?,
    )?;
    settled(&stage, page).await?;
    let mut alone = Vec::new();
    for number in TIMES..2 * TIMES {
        let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
        let version = read.await?.version;
        let before = Instant::now();
        exchange_at(&member, page, number, version).await?;
        alone.push(before.elapsed());
    }
    show("exchange alone", alone)?;
    show(
        "read, just edited",
        times(async |it| {
            write(&member, page, "x".to_owned()).await?;
            markdown(it).await
        })
        .await?,
    )?;
    show(
        "append",
        times(async |_| write(&member, page, "One more line".to_owned()).await).await?,
    )?;

    // Somebody types on the page while eight programs read it as fast as they can.
    let mut mia = PageClient::open(at(&stage, page), &a.member, Browser::new(1)?).await?;
    let typed = async |mia: &mut PageClient| -> Result<Vec<Duration>> {
        let mut typed = Vec::new();
        for number in 0..60 {
            let before = Instant::now();
            mia.write(&format!("Typed {number}")).await?;
            mia.saved().await?;
            typed.push(before.elapsed());
            mia.listen(Duration::from_millis(50)).await?;
        }
        Ok(typed)
    };
    show("typing, alone", typed(&mut mia).await?)?;
    let over = tokio::sync::watch::Sender::new(false);
    let readers = (0..6).map(|_| {
        let is_over = over.subscribe();
        let member = &member;
        async move {
            let mut count = 0_usize;
            while !*is_over.borrow() {
                let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
                read.await?;
                count += 1;
            }
            anyhow::Ok(count)
        }
    });
    let typing = async {
        let typed = typed(&mut mia).await;
        over.send_replace(true);
        typed
    };
    let (counts, typed) = tokio::try_join!(try_join_all(readers), typing)?;
    show("typing, 6 readers", typed)?;
    let mut out = std::io::stdout();
    writeln!(out, "  they read it {} times", counts.iter().sum::<usize>())?;
    writeln!(out, "  the server has {} MiB", memory(&stage)?)?;
    stage.end().await
}

#[tokio::test]
#[ignore = "takes a while, and says something only with a release build"]
async fn a_large_page_that_six_people_read() -> Result<()> {
    let stage = as_in_the_image().await?;
    let (a, page) = (&stage.world.a, stage.pages.root);
    let member = stage.member(&a.member)?;
    // 6 MiB in all.
    for _ in 0..2 {
        write(&member, page, text(30_000)).await?;
    }
    let mut out = std::io::stdout();
    writeln!(out, "  before: {} MiB", memory(&stage)?)?;
    // Nothing is made of it, so each has to read the document.
    let stale = "UPDATE page_projection SET projector_version = 0";
    stage.db.run(stale, &[]).await?;
    let mut people = Vec::new();
    for actor in [&a.owner, &a.admin, &a.member, &a.owner, &a.admin, &a.member] {
        people.push(stage.member(actor)?);
    }
    let read = async |member: &Member| {
        let before = Instant::now();
        let read = member.call("read_page", &[&page]).get::<MarkdownBody>();
        ensure!(read.await?.markdown.len() > 1_000_000);
        anyhow::Ok(before.elapsed())
    };
    show("6 MiB, once", vec![read(&member).await?])?;
    writeln!(out, "  after that: {} MiB", memory(&stage)?)?;
    let reads = people.iter().map(read);
    show("6 MiB, six at once", try_join_all(reads).await?)?;
    writeln!(out, "  after: {} MiB", memory(&stage)?)?;
    stage.end().await
}

#[tokio::test]
#[ignore = "takes a while, and says something only with a release build"]
async fn a_copy_of_a_thousand_pages() -> Result<()> {
    let stage = as_in_the_image().await?;
    let a = &stage.world.a;
    let tree = Tree::new(&stage.db, a);
    let bodies = Bodies::new(&stage.db, a).await?;
    let top = tree.page(stage.pages.team.top(), "Archive").await?;
    let lines: Vec<_> = (0..40)
        .map(|it| paragraph(&format!("Line {it} of a page")))
        .collect();
    for number in 0..999 {
        let parent = ParentRef::Page { page_id: top };
        let page = tree.page(parent, &format!("Page {number}")).await?;
        bodies.write(page, &lines).await?;
    }
    let member = stage.member(&a.member)?;
    let mut out = std::io::stdout();
    for _ in 0..3 {
        let copy = member.call("duplicate_page", &[&top]);
        let subpages = SubpageCopy::All;
        let copy = copy.body(&DuplicatePage { subpages });
        let before = Instant::now();
        let copied: DuplicatedPage = copy.get().await?;
        let took = before.elapsed();
        writeln!(
            out,
            "  1,000 pages of 40 lines: {took:.1?}, {} MiB",
            memory(&stage)?
        )?;
        let below = "SELECT count(*)::text FROM pages p JOIN page_doc d ON d.page_id = p.id
                      WHERE p.parent_id = $1::uuid";
        let copy = copied.page.node.id.0.to_string();
        let below = stage.db.texts(below, &[&copy]).await?;
        let below = below.into_iter().flatten().next();
        ensure!(below.context("no rows")? == "999");
    }
    // As much text as one copy may have.
    let long = tree.page(stage.pages.team.top(), "Books").await?;
    for number in 0..8 {
        let parent = ParentRef::Page { page_id: long };
        let page = tree.page(parent, &format!("Book {number}")).await?;
        let lines: Vec<_> = (0..40_000)
            .map(|it| {
                paragraph(&format!(
                    "Line {it} of a book that goes on and on for a long time"
                ))
            })
            .collect();
        bodies.write(page, &lines).await?;
    }
    let size = "SELECT (sum(octet_length(snapshot)) / 1048576)::int::text FROM page_doc
                 WHERE page_id IN (SELECT id FROM pages WHERE parent_id = $1::uuid)";
    let size = stage.db.texts(size, &[&long.0.to_string()]).await?;
    let copy = member.call("duplicate_page", &[&long]);
    let subpages = SubpageCopy::All;
    let copy = copy.body(&DuplicatePage { subpages });
    let before = Instant::now();
    copy.get::<DuplicatedPage>().await?;
    let took = before.elapsed();
    writeln!(
        out,
        "  8 pages, {size:?} MiB: {took:.1?}, {} MiB",
        memory(&stage)?
    )?;
    stage.end().await
}
