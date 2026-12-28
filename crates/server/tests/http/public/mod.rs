//! Pages for people without an account, as they and the people who share them see it.

mod consent;
mod dialog;
mod files;
mod limits;
mod marked;
mod packed;
mod shown;
mod told;
mod wrong;

use anyhow::Result;
use axum::http::Method;
use zettel_api::PageId;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, PublicWorld, World};

use crate::support::{Answer, App};

/// A workspace with a page that everybody can read.
pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) public: PublicWorld,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            public: PublicWorld::create(&db, &world.a, &pages).await?,
            pages,
            app: App::new(&db),
            world,
            db,
        })
    }

    /// Asks as somebody without an account who has the link of the open page.
    pub(super) async fn visit(&self, rest: &str) -> Result<Answer> {
        visit(&self.app, &self.public.secret, rest).await
    }
}

/// Asks with a link, and nothing else.
pub(super) async fn visit(app: &App, secret: &str, rest: &str) -> Result<Answer> {
    let uri = format!("/api/shared/{secret}{rest}");
    app.call(Method::GET, &uri).send().await
}

pub(super) fn page(page: PageId) -> String {
    format!("/pages/{}", page.0)
}
