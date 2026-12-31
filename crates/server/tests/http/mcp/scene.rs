//! A workspace with pages, and assistants of its people.

use anyhow::Result;
use zettel_api::TokenScope;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use super::Assistant;
use crate::support::App;
use crate::tenancy::world;

pub(super) struct Scene {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) world: World,
    pub(super) pages: PageWorld,
}

impl Scene {
    pub(super) async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            db,
            app,
            world,
            pages,
        })
    }

    pub(super) async fn assistant(&self, of: &Actor) -> Result<Assistant> {
        let token = self
            .world
            .a
            .api_token(&self.db, of, TokenScope::Admin)
            .await?;
        Ok(Assistant::new(&self.app, token))
    }
}
