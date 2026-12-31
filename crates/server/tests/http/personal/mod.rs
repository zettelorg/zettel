//! Favourites and recent pages, as a client sees them. The rules are tested with the database, in
//! `crates/db/tests/db/personal.rs`.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, FavoriteList, PageId, RecentPageList};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::support::{Answer, App};

/// The member of workspace A at a browser.
struct Member {
    db: TestDb,
    app: App,
    world: World,
    pages: PageWorld,
}

impl Member {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        Ok(Self {
            pages: PageWorld::create(&db, &world.a).await?,
            app: App::new(&db),
            world,
            db,
        })
    }

    async fn send(&self, method: Method, rest: &str, body: Value) -> Result<Answer> {
        let uri = format!("/api/workspaces/{}{rest}", self.world.a.id.0);
        let call = self.app.call(method, &uri).cookie(&self.world.a.member);
        call.json(body.to_string()).send().await
    }

    async fn favorites(&self) -> Result<Vec<PageId>> {
        let list = self.send(Method::GET, "/favorites", Value::Null).await?;
        let list = list.json::<FavoriteList>()?.items;
        Ok(list.into_iter().map(|favorite| favorite.page_id).collect())
    }
}

#[tokio::test]
async fn a_page_becomes_a_favourite_moves_and_goes() -> Result<()> {
    let member = Member::new().await?;
    let PageWorld { root, child, .. } = member.pages;
    let path = |page: PageId| format!("/pages/{}/favorite", page.0);
    let last = json!({ "order": { "to": "last" } });
    for page in [root, child] {
        let set = member.send(Method::PUT, &path(page), last.clone()).await?;
        assert_eq!(set.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(member.favorites().await?, [root, child]);
    let before = json!({ "order": { "to": "before", "page_id": root } });
    member
        .send(Method::PUT, &path(child), before.clone())
        .await?;
    assert_eq!(member.favorites().await?, [child, root]);
    let itself = member.send(Method::PUT, &path(root), before).await?;
    assert_eq!(itself.refused_as()?, (400, ApiErrorCode::BadRequest));
    for _ in 0..2 {
        let removed = member
            .send(Method::DELETE, &path(child), Value::Null)
            .await?;
        assert_eq!(removed.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(member.favorites().await?, [root]);
    member.db.close().await
}

#[tokio::test]
async fn an_opened_page_is_recent() -> Result<()> {
    let member = Member::new().await?;
    let PageWorld { root, diary, .. } = member.pages;
    for page in [root, diary] {
        let path = format!("/pages/{}/visit", page.0);
        let visited = member.send(Method::PUT, &path, Value::Null).await?;
        assert_eq!(visited.status, StatusCode::NO_CONTENT);
    }
    let list = member.send(Method::GET, "/recent", Value::Null).await?;
    let list = list.json::<RecentPageList>()?.items;
    let pages: Vec<PageId> = list.iter().map(|visit| visit.page_id).collect();
    assert_eq!(pages, [diary, root]);
    member.db.close().await
}
