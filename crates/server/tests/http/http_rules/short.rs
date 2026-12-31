//! An address without its workspace. A program leaves it out, because its token is for one workspace, and gets what the
//! whole address gives.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey, PageId, TokenScope};
use zettel_test_support::fixtures::{PageWorld, World};
use zettel_test_support::{TestDb, until};

use crate::support::{Answer, App, Call};

struct Scene {
    db: TestDb,
    world: World,
    pages: PageWorld,
    app: App,
}

impl Scene {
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

    async fn token(&self, scope: TokenScope) -> Result<String> {
        let a = &self.world.a;
        a.api_token(&self.db, &a.member, scope).await
    }

    /// What follows `/api/`, with the workspace before it.
    fn whole(&self, rest: &str) -> String {
        format!("/api/workspaces/{}/{rest}", self.world.a.id.0)
    }

    fn call(&self, method: Method, uri: &str, token: &str, body: &Value) -> Call {
        self.call_at(&self.app, method, uri, token, body)
    }

    fn call_at(&self, app: &App, method: Method, uri: &str, token: &str, body: &Value) -> Call {
        // A program says nothing about where it comes from.
        let call = app.call_from_anywhere(method, uri);
        let call = call.header(header::AUTHORIZATION, format!("Bearer {token}"));
        if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        }
    }

    async fn get(&self, uri: &str, token: &str) -> Result<Answer> {
        self.call(Method::GET, uri, token, &Value::Null)
            .send()
            .await
    }
}

/// Also what is refused: a scope that is too small, a page that is not there, a name that no route has.
#[tokio::test]
async fn a_program_gets_what_the_whole_address_gives() -> Result<()> {
    let scene = Scene::new().await?;
    let token = scene.token(TokenScope::Read).await?;
    let page = scene.pages.root.0;
    for rest in [
        format!("pages/{page}"),
        format!("pages/{}", page.simple()),
        "spaces".to_owned(),
        "tags?limit=x".to_owned(),
        format!("pages/{}", PageId::generate().0),
        format!("pages/{}", scene.pages.diary.0),
        format!("pages/{page}/nothing"),
        "members/x".to_owned(),
        "tokens".to_owned(),
    ] {
        let short = scene.get(&format!("/api/{rest}"), &token).await?;
        let whole = scene.get(&scene.whole(&rest), &token).await?;
        assert_eq!(short.status, whole.status, "{rest}");
        assert_eq!(short.body, whole.body, "{rest}");
    }
    let made = scene.call(Method::POST, "/api/tags", &token, &json!({ "name": "x" }));
    let made = made.send().await?;
    assert_eq!(made.refused_as()?, (403, ApiErrorCode::Forbidden));
    let message = made.error()?.message;
    assert!(
        message.contains("the scope `write`") && message.contains("has the scope `read`"),
        "{message}"
    );
    scene.db.close().await
}

/// The name of a change is that of its whole address, so whoever sends it again in the other form makes nothing twice.
#[tokio::test]
async fn a_change_is_the_same_one_by_either_address() -> Result<()> {
    let scene = Scene::new().await?;
    let token = scene.token(TokenScope::Write).await?;
    let new = json!({ "name": "Garden" });
    let key = ChangeKey::generate();
    let send = async |uri: &str| {
        let call = scene.call(Method::POST, uri, &token, &new);
        call.key(key).send().await
    };
    let made = send("/api/tags").await?;
    assert!(made.status.is_success(), "{made:?}");
    let again = send(&scene.whole("tags")).await?;
    assert_eq!(again.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    // The line of the second one is taken back a moment after its answer.
    let noted = "SELECT outcome FROM token_activity WHERE operation = 'create_tag'";
    until("there is one line, of what was done", async || {
        Ok(scene.db.texts(noted, &[]).await? == [Some("done".to_owned())])
    })
    .await?;
    scene.db.close().await
}

/// The answer got lost, and the token was deleted before the same request came again. Whoever hears that they are not let
/// in takes it for the news that nothing was made, and makes it a second time in another way.
#[tokio::test]
async fn a_change_that_was_made_is_not_refused_when_its_token_is_gone() -> Result<()> {
    let scene = Scene::new().await?;
    let token = scene.token(TokenScope::Write).await?;
    let new = json!({ "name": "Garden" });
    let key = ChangeKey::generate();
    let send = async |app: &App, uri: &str, key: Option<ChangeKey>| {
        let call = scene.call_at(app, Method::POST, uri, &token, &new);
        match key {
            Some(key) => call.key(key).send().await,
            None => call.send().await,
        }
    };
    let made = send(&scene.app, "/api/tags", Some(key)).await?;
    assert!(made.status.is_success(), "{made:?}");
    let revoke = "DELETE FROM api_tokens WHERE scope = 'write'";
    assert!(scene.db.run(revoke, &[]).await? > 0);

    // One that knows whose the token was, and one that was started since.
    for app in [&scene.app, &App::new(&scene.db)] {
        for uri in ["/api/tags".to_owned(), scene.whole("tags")] {
            let again = send(app, &uri, Some(key)).await?;
            assert_eq!(again.refused_as()?, (409, ApiErrorCode::AlreadyDone));
            assert_eq!(again.error()?.made, None);
        }
        for never in [None, Some(ChangeKey::generate())] {
            let refused = send(app, "/api/tags", never).await?;
            assert_eq!(refused.refused_as()?, (401, ApiErrorCode::Unauthenticated));
        }
    }

    // If nobody can look, that is the answer.
    let away = "ALTER TABLE done_changes RENAME TO kept_changes";
    scene.db.run(away, &[]).await?;
    let unsaid = send(&App::new(&scene.db), "/api/tags", Some(key)).await?;
    assert_eq!(unsaid.refused_as()?, (503, ApiErrorCode::Unavailable));
    scene.db.close().await
}

/// A path has ids alone: an address says the title of its page, and paths are written into the log.
#[tokio::test]
async fn a_page_is_named_by_its_address_in_a_body_and_not_in_a_path() -> Result<()> {
    let scene = Scene::new().await?;
    let token = scene.token(TokenScope::Write).await?;
    let id = scene.pages.root.0;
    let address = format!("https://notes.example.org/w/family/p/soup-{}", id.simple());
    let new = json!({ "title": "Leeks", "parent_page_id": address });
    let made = scene.call(Method::POST, "/api/pages", &token, &new);
    let made = made.send().await?;
    assert_eq!(made.status, StatusCode::CREATED, "{made:?}");

    let written = address.replace(':', "%3A").replace('/', "%2F");
    let page = scene.get(&format!("/api/pages/{written}"), &token).await?;
    assert_eq!(page.refused_as()?, (400, ApiErrorCode::BadRequest));
    let error = page.error()?;
    assert_eq!(error.field.as_deref(), Some("page_id"));
    assert!(error.message.contains("the id alone"), "{}", error.message);
    scene.db.close().await
}

#[tokio::test]
async fn whoever_shows_no_good_token_has_to_say_more() -> Result<()> {
    let scene = Scene::new().await?;
    let uri = format!("/api/pages/{}", scene.pages.root.0);
    let nobody = (401, ApiErrorCode::Unauthenticated);
    assert_eq!(scene.app.get(&uri).await?.refused_as()?, nobody);
    let stranger = scene.get(&uri, "junk").await?;
    assert_eq!(stranger.refused_as()?, nobody);

    let token = scene.token(TokenScope::Read).await?;
    assert_eq!(scene.get(&uri, &token).await?.status, StatusCode::OK);
    let revoke = "DELETE FROM api_tokens WHERE scope = 'read'";
    assert!(scene.db.run(revoke, &[]).await? > 0);
    // The first one still knows whose it was, and the second does not.
    for _ in 0..2 {
        assert_eq!(scene.get(&uri, &token).await?.refused_as()?, nobody);
    }

    let person = scene.app.call(Method::GET, &uri);
    let person = person.cookie(&scene.world.a.member).send().await?;
    assert_eq!(person.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(person.error()?.field.as_deref(), Some("workspace_id"));
    assert!(person.headers.contains_key("x-request-id"));
    scene.db.close().await
}

#[tokio::test]
async fn without_the_database_it_is_not_said_that_there_is_no_such_token() -> Result<()> {
    let scene = Scene::new().await?;
    let token = scene.token(TokenScope::Read).await?;
    let away = App::without_database()?;
    let call = away.call_from_anywhere(Method::GET, "/api/spaces");
    let answer = call.header(header::AUTHORIZATION, format!("Bearer {token}"));
    let answer = answer.send().await?;
    assert_eq!(answer.refused_as()?, (503, ApiErrorCode::Unavailable));

    // Also if it is there, and cannot say whose the token is.
    let hide = "ALTER TABLE api_tokens RENAME TO gone";
    scene.db.run(hide, &[]).await?;
    let answer = scene.get("/api/spaces", &token).await?;
    assert_eq!(answer.refused_as()?, (503, ApiErrorCode::Unavailable));
    scene.db.close().await
}
