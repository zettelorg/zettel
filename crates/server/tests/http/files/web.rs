//! A server whose pages can be written, and an internet that it fetches from.

use std::net::{IpAddr, SocketAddr};

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::Value;
use zettel_api::{ChangeKey, FileList, PageId, UploadedFile};
use zettel_fetch_mock::{Internet, Reply};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, BodyWorld, PageWorld, World};

use crate::support::{Answer, App};

pub(super) const SITE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(93, 184, 216, 34));

pub(super) struct Web {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) bodies: BodyWorld,
    pub(super) internet: Internet,
}

impl Web {
    /// `reply`: what `example.org` answers to a path.
    pub(super) async fn new(reply: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let bodies = BodyWorld::create(&db, &world.a, &pages).await?;
        let internet = Internet::new();
        internet.name("example.org", &[&[SITE]]);
        internet.site(SocketAddr::new(SITE, 80), reply);
        let app = App::with_rooms(&db).await?.fetching_from(&internet)?;
        Ok(Self {
            db,
            app,
            world,
            pages,
            bodies,
            internet,
        })
    }

    pub(super) fn address(&self, page: PageId, rest: &str) -> String {
        let workspace = self.world.a.id.0;
        format!("/api/workspaces/{workspace}/pages/{}/{rest}", page.0)
    }

    /// Has the server fetch something, as `who`.
    pub(super) async fn fetch(
        &self,
        who: &Actor,
        page: PageId,
        body: &Value,
        key: ChangeKey,
    ) -> Result<Answer> {
        let address = self.address(page, "files/fetch");
        let call = self.app.call(Method::POST, &address).cookie(who);
        call.json(body.to_string()).key(key).send().await
    }

    /// The same as the member, on a page that has no files, when it works.
    pub(super) async fn fetched(&self, body: &Value) -> Result<UploadedFile> {
        let (member, page) = (&self.world.a.member, self.pages.child);
        let answer = self
            .fetch(member, page, body, ChangeKey::generate())
            .await?;
        anyhow::ensure!(answer.status == StatusCode::CREATED, "{answer:?}");
        answer.json()
    }

    pub(super) async fn text(&self, page: PageId) -> Result<String> {
        let address = self.address(page, "markdown");
        let read = self.app.call(Method::GET, &address);
        let read: Value = read.cookie(&self.world.a.member).send().await?.json()?;
        read["markdown"]
            .as_str()
            .map(str::to_owned)
            .context("no text")
    }

    /// The names of the files on a page, oldest first.
    pub(super) async fn files(&self, page: PageId) -> Result<Vec<String>> {
        let list = self.app.call(Method::GET, &self.address(page, "files"));
        let list: FileList = list.cookie(&self.world.a.owner).send().await?.json()?;
        Ok(list
            .files
            .into_iter()
            .map(|file| file.name.into())
            .collect())
    }

    pub(super) async fn close(self) -> Result<()> {
        self.app.stop().await;
        self.db.close().await
    }
}
