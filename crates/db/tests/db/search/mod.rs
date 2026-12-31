//! What an index is filled with, and what may be shown of what it finds.

mod again;
mod checked;
mod fed;
mod own;

use anyhow::Result;
use zettel_api::PageId;
use zettel_db::DbError;
use zettel_db::search::Confirmed;
use zettel_test_support::fixtures::{Bodies, TagWorld, paragraph};

use crate::tree::support::Stage;

/// Pages, and tags on them.
struct Library {
    stage: Stage,
    tags: TagWorld,
}

impl Library {
    async fn new() -> Result<Self> {
        let stage = Stage::new().await?;
        let tags = TagWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
        Ok(Self { stage, tags })
    }

    async fn write(&self, page: PageId, lines: &[&str]) -> Result<()> {
        let bodies = Bodies::new(&self.stage.test_db, &self.stage.world.a).await?;
        let blocks: Vec<_> = lines.iter().map(|line| paragraph(line)).collect();
        bodies.write(page, &blocks).await?;
        Ok(())
    }

    /// Every page of the workspace, whoever can read it, but for one.
    fn all(&self) -> Vec<PageId> {
        let pages = &self.stage.pages;
        vec![
            pages.root,
            pages.child,
            pages.restricted,
            pages.extended,
            pages.trashed,
            pages.trashed_child,
            pages.orphaned,
            pages.shared,
            pages.diary,
        ]
    }

    async fn run(&self, sql: &'static str, page: PageId) -> Result<()> {
        let id = page.0.to_string();
        let changed = self.stage.test_db.run(sql, &[&id]).await?;
        assert!(changed > 0, "{sql}");
        Ok(())
    }
}

fn sorted(pages: impl IntoIterator<Item = PageId>) -> Vec<PageId> {
    let mut pages: Vec<PageId> = pages.into_iter().collect();
    pages.sort_unstable();
    pages
}

fn ids(confirmed: Result<Vec<Confirmed>, DbError>) -> Result<Vec<PageId>> {
    Ok(sorted(confirmed?.iter().map(Confirmed::id)))
}
