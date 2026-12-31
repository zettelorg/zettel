//! How long the statements take, with a disk that is waited for. Run by hand, against a Postgres of your
//! own: the one of the other tests does not wait for its disk.
//!
//! ```text
//! ZETTEL_TEST_DATABASE_URL=… cargo nextest run --release -p zettel-db --run-ignored only --no-capture cost
//! ```

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use zettel_api::{Block, PageId, ParentRef};
use zettel_collab::{Batch, LogSeq, SaveResult};
use zettel_db::body::{NewSnapshot, PageContent, Projection, Within};
use zettel_doc::blocks::{read, seed};
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::{Tree, paragraph};
use zettel_test_support::open_page::{OpenPage, Tab, load};

use super::support::{FIRST, Server, end, point};

/// Prints the middle, the 95th of 100 and the longest.
fn show(what: &str, mut took: Vec<Duration>) {
    took.sort_unstable();
    let at = |part: usize| took[(took.len() * part / 100).min(took.len() - 1)];
    let (p50, p95, most) = (at(50), at(95), at(100));
    println!(
        "{what}: p50 {p50:.1?}, p95 {p95:.1?}, longest {most:.1?} of {}",
        took.len()
    );
}

async fn time<T>(took: &mut Vec<Duration>, work: impl Future<Output = Result<T>>) -> Result<T> {
    let work = Box::pin(work);
    let began = Instant::now();
    let done = work.await?;
    took.push(began.elapsed());
    Ok(done)
}

/// Other pages with a body, so that a statement that looks at all of them shows it.
async fn crowd(server: &Server, pages: i32, entries: i32) -> Result<()> {
    let pool: &PgPool = server.test_db.pool();
    sqlx::query(
        "WITH made AS (
           INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
           SELECT p.workspace_id, uuidv7(), p.space_id, 'z' || lpad(n::text, 8, '0'), l.id, 'Page ' || n
             FROM pages p JOIN access_lists l ON l.space_id = p.space_id AND l.page_id IS NULL,
                  generate_series(1, $2) n
            WHERE p.id = $1 RETURNING workspace_id, id
         ) INSERT INTO page_doc (workspace_id, page_id, schema_version) SELECT workspace_id, id, 1 FROM made",
    )
    .bind(server.pages.root.0)
    .bind(pages)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, writer, created_at)
         SELECT d.workspace_id, d.page_id, 1, n, sha256(d.page_id::text::bytea), uuidv7(),
                now() - interval '8 days'
           FROM page_doc d JOIN pages p ON p.id = d.page_id, generate_series(1, $1) n
          WHERE p.title LIKE 'Page %'",
    )
    .bind(entries)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version,
                                      blocks, search_text)
         SELECT d.workspace_id, d.page_id, 1, $1, d.snapshot_writer, 3, '[]', ''
           FROM page_doc d JOIN pages p ON p.id = d.page_id WHERE p.title LIKE 'Page %'",
    )
    .bind(entries)
    .execute(pool)
    .await?;
    sqlx::query("ANALYZE").execute(pool).await?;
    Ok(())
}

struct Busy {
    open: OpenPage,
    tab: Tab,
}

async fn busy(server: &Server, pages: usize) -> Result<Vec<Busy>> {
    let tree = Tree::new(&server.test_db, &server.world.a);
    let root = server.pages.root;
    let mut busy = Vec::new();
    for number in 0..pages {
        let page = tree
            .page(ParentRef::Page { page_id: root }, &format!("Busy {number}"))
            .await?;
        let (open, tab) = server.typist(page, 11).await?;
        busy.push(Busy { open, tab });
    }
    Ok(busy)
}

/// Everybody types a line, and all of it is saved in `parts` saves at the same time.
async fn round(server: &Server, busy: &mut [Busy], parts: usize) -> Result<Vec<Duration>> {
    let mut batches: Vec<Arc<Batch>> = Vec::new();
    for page in busy.iter_mut() {
        page.open
            .type_line(&mut page.tab, "Some words that somebody types")?;
        batches.extend(page.open.batch());
    }
    let saves = batches
        .chunks(batches.len().div_ceil(parts))
        .map(async |part| {
            let began = Instant::now();
            let outcomes = server.db().save_bodies(server.writer(), part).await?;
            anyhow::Ok((began.elapsed(), outcomes))
        });
    let mut took = Vec::new();
    let mut outcomes = Vec::new();
    for saved in futures_util::future::join_all(saves).await {
        let (time, ended) = saved?;
        took.push(time);
        outcomes.extend(ended);
    }
    for (page, outcome) in busy.iter_mut().zip(outcomes) {
        assert_eq!(outcome.result(), SaveResult::Saved);
        page.open.ended(outcome);
    }
    Ok(took)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "measures, and is run by hand"]
async fn many_busy_pages() -> Result<()> {
    let server = Server::start().await?;
    crowd(&server, 20_000, 5).await?;
    let mut busy = busy(&server, 200).await?;
    for (pages, parts) in [(1, 1), (30, 1), (200, 1), (200, 4)] {
        let mut took = Vec::new();
        for _ in 0..40 {
            took.extend(round(&server, &mut busy[..pages], parts).await?);
        }
        show(&format!("{pages} pages in {parts} saves at once"), took);
    }
    server.close().await
}

/// A page with so many entries and no snapshot.
async fn long_log(server: &Server, page: PageId, entries: usize) -> Result<()> {
    let (mut open, mut tab) = server.typist(page, 11).await?;
    for _ in 0..entries {
        open.type_into_first(&mut tab, "word ")?;
    }
    server.save_all(&mut open).await
}

#[tokio::test]
#[ignore = "measures, and is run by hand"]
async fn a_long_log() -> Result<()> {
    let server = Server::start().await?;
    crowd(&server, 20_000, 5).await?;
    let page = server.pages.child;
    long_log(&server, page, 2_000).await?;
    let body = server.body(page).await?;
    let start = point(&server.read(page).await?);
    let (_, _, writer) = start.parts();
    let near = zettel_api::BodyPoint::new(1, 1_990, writer);
    let far = zettel_api::BodyPoint::new(1, 10, writer);
    let mut took = [const { Vec::new() }; 5];
    for _ in 0..40 {
        time(&mut took[0], server.read_for_room(page)).await?;
        time(&mut took[1], async {
            Ok(server.db().log_view(&body, &near).await?)
        })
        .await?;
        time(&mut took[2], async {
            Ok(server.db().log_view(&body, &far).await?)
        })
        .await?;
        let after = |seq| server.db().log_after(&body, FIRST, LogSeq::new(seq));
        time(&mut took[3], async { Ok(after(10).await?) }).await?;
        time(&mut took[4], async { Ok(after(1_990).await?) }).await?;
    }
    let names = [
        "open 2,000 entries",
        "look for a point 10 entries back",
        "look for a point 1,990 entries back",
        "read 1,000 entries",
        "read 10 entries",
    ];
    names
        .iter()
        .zip(took)
        .for_each(|(name, took)| show(name, took));
    server.close().await
}

#[tokio::test]
#[ignore = "measures, and is run by hand"]
async fn a_large_page() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let body = server.body(page).await?;
    let words = "Some words that somebody has typed on a page that is large. ".repeat(4);
    let blocks: Vec<Block> = (0..22_000).map(|_| paragraph(&words)).collect();
    let snapshot = seed(&blocks)?;
    println!("snapshot of {} bytes", snapshot.as_bytes().len());
    let mut open = server.typist(page, 11).await?;
    let mut took = [const { Vec::new() }; 5];
    for number in 0..10_u32 {
        open.0.type_line(&mut open.1, "One more")?;
        time(&mut took[0], server.save_all(&mut open.0)).await?;
        let last = server.read(page).await?.last;
        let new = NewSnapshot {
            generation: FIRST,
            replaces: LogSeq::new(number),
            through: last,
            snapshot: snapshot.clone(),
        };
        let stored = time(&mut took[1], async {
            Ok(server
                .db()
                .store_snapshot(server.writer(), &body, &new)
                .await?)
        });
        assert!(stored.await?);
        let read_again = time(&mut took[2], server.read_for_room(page)).await?;
        let at = end(&server.read(page).await?);
        let document = load(&read_again.content, ClientId::random())?;
        let content = PageContent::new(read(&document.tree()?));
        let projection = Projection { at, content };
        time(&mut took[3], async {
            Ok(server
                .db()
                .store_projection(server.writer(), &body, &projection)
                .await?)
        })
        .await?;
        time(&mut took[4], async {
            let projected = server
                .db()
                .projected_body(&body, usize::MAX)
                .await?
                .and_then(Within::whole);
            Ok(projected.context("not projected")?.blocks().await?)
        })
        .await?;
    }
    let names = [
        "save a line",
        "store the snapshot",
        "open",
        "store the projection",
        "read the projection",
    ];
    names
        .iter()
        .zip(took)
        .for_each(|(name, took)| show(name, took));
    server.close().await
}

#[tokio::test]
#[ignore = "measures, and is run by hand"]
async fn the_whole_server() -> Result<()> {
    let server = Server::start().await?;
    crowd(&server, 20_000, 10).await?;
    let mut took = Vec::new();
    for _ in 0..10 {
        time(&mut took, async {
            Ok(server.db().bodies_behind(None, 20).await?)
        })
        .await?;
    }
    show("look for unsettled pages among 20,000", took);
    let mut took = Vec::new();
    for _ in 0..5 {
        time(&mut took, async {
            Ok(server.db().clean_log(server.writer()).await?)
        })
        .await?;
    }
    show(
        "look for old entries that nobody needs, and there are none",
        took,
    );
    sqlx::query(
        "UPDATE page_doc d SET snapshot_seq = 10 FROM pages p WHERE p.id = d.page_id AND p.title LIKE 'Page %'",
    )
    .execute(server.test_db.pool())
    .await?;
    let mut took = Vec::new();
    for _ in 0..20 {
        let cleaned = time(&mut took, async {
            Ok(server.db().clean_log(server.writer()).await?)
        });
        assert_eq!(cleaned.await?, 5_000);
    }
    show("delete 5,000 entries of 200,000", took);
    server.close().await
}
