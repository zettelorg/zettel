//! A disk that is really full. Run by hand, because the Postgres for it has to live on a small disk:
//!
//! ```text
//! docker run -d --name small -p 127.0.0.1:55499:5432 -e POSTGRES_PASSWORD=postgres \
//!   --tmpfs /var/lib/postgresql:size=500m --entrypoint sh postgres:18-alpine -c '
//!     mkdir /var/lib/postgresql/spare; dd if=/dev/zero of=/var/lib/postgresql/spare/file bs=1M count=150
//!     while true; do docker-entrypoint.sh postgres; sleep 1; done'
//! ZETTEL_TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55499/postgres \
//!   cargo nextest run -p zettel-db --run-ignored only --no-capture full_disk
//! docker exec small rm /var/lib/postgresql/spare/file    # when it says that the disk is full
//! ```

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use zettel_api::{Block, ParentRef};
use zettel_collab::{Batch, BatchOutcome, SaveResult};
use zettel_db::body::SaveError;
use zettel_doc::blocks::{SearchText, read};
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::Tree;
use zettel_test_support::open_page::load;

use super::support::Server;

/// Lines of 700 KB, on so many pages. A page may have 16 MiB.
const LINES: usize = 20;
const PAGES: usize = 60;

/// Until somebody has made room.
const PATIENCE: Duration = Duration::from_mins(2);

/// A line that does not compress.
fn line(number: usize, noise: &mut u64) -> String {
    let mut text = format!("{number} ");
    while text.len() < 700_000 {
        *noise ^= *noise << 13;
        *noise ^= *noise >> 7;
        *noise ^= *noise << 17;
        text.push_str(&noise.to_string());
    }
    text
}

/// Since when nothing can be saved, if that is so.
struct Outage(Option<Instant>);

impl Outage {
    /// Tries for as long as it takes. The first error is printed.
    async fn save(&mut self, server: &Server, batch: &Arc<Batch>) -> Result<BatchOutcome> {
        loop {
            let batches = std::slice::from_ref(batch);
            let error = match server.db().save_bodies(server.writer(), batches).await {
                Ok(mut outcomes) => match outcomes.pop() {
                    Some(saved) if saved.result() == SaveResult::Saved => return Ok(saved),
                    // Postgres still has the first attempt.
                    other => format!("{other:?}"),
                },
                Err(SaveError::Fenced) => anyhow::bail!("it is the only server"),
                Err(error) => format!("{error:?}"),
            };
            if self.0.is_none() {
                println!("the disk is full: {error}");
            }
            let since = self.0.get_or_insert_with(Instant::now);
            ensure!(since.elapsed() < PATIENCE, "nobody made room: {error}");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

#[tokio::test]
#[ignore = "needs a Postgres on a small disk"]
async fn what_was_saved_before_the_disk_was_full_is_there_and_the_rest_follows() -> Result<()> {
    let server = Server::start().await?;
    let tree = Tree::new(&server.test_db, &server.world.a);
    let parent = ParentRef::Page {
        page_id: server.pages.root,
    };
    let mut pages = Vec::new();
    for number in 0..PAGES {
        pages.push(tree.page(parent, &format!("Page {number}")).await?);
    }
    let (mut outage, mut noise) = (Outage(None), 1);
    let mut written = Vec::new();
    for page in pages {
        let (mut open, mut tab) = server.typist(page, 11).await?;
        for number in 0..LINES {
            open.type_line(&mut tab, &line(number, &mut noise))?;
            while let Some(batch) = open.batch() {
                open.ended(outage.save(&server, &batch).await?);
            }
        }
        written.push(page);
        if outage.0.is_some() {
            break;
        }
    }
    ensure!(outage.0.is_some(), "the disk is too large");
    println!(
        "there is room again, and {} pages are written",
        written.len()
    );
    // One at a time: the text of a whole page is cut after some of them.
    let number = |block: &Block| {
        let text = SearchText::of(std::slice::from_ref(block));
        text.to_stored().split(' ').next()?.parse().ok()
    };
    let expected: Vec<usize> = (0..LINES).rev().collect();
    for page in written {
        let document = load(&server.read(page).await?.content, ClientId::random())?;
        let blocks = read(&document.tree()?);
        let numbers: Vec<usize> = blocks.iter().filter_map(number).collect();
        assert_eq!(numbers, expected, "each once, the last at the top");
    }
    server.close().await
}
