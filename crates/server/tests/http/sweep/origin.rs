//! The world of an area, made once. Every check of every case needs one that nobody has changed yet, and gets a copy.

use anyhow::Result;
use zettel_test_support::{Original, TestDb};

use super::world::World;

pub(super) struct Origin {
    db: Original,
    world: Box<World>,
}

impl Origin {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        // The world is large, and so is what makes it: it is not carried in every test that waits here.
        let world = Box::new(Box::pin(World::create(&db)).await?);
        let db = db.into_original().await?;
        Ok(Self { db, world })
    }

    /// A database with that world in it, which has the same ids in each.
    pub(super) async fn copy(&self) -> Result<(TestDb, Box<World>)> {
        Ok((self.db.copy().await?, self.world.clone()))
    }

    pub(super) async fn close(self) -> Result<()> {
        self.db.close().await
    }
}
