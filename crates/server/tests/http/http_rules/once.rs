//! The `Change-Key`: which one is taken, what it is compared with, and what the second request is told
//! whatever stops it. That every route does a change once is in `sweep/once.rs`.

use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey, Made, PageId, SetupToken, StoredFile};
use zettel_db::{Db, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use super::body_limit::LIMIT;
use crate::support::{Answer, App, CHANGE_KEY, Call};
use crate::tenancy::{uri, world};

const NAME: &str = "/api/me";

struct Scene {
    db: TestDb,
    world: World,
    app: App,
}

impl Scene {
    async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        Ok(Self { db, world, app })
    }

    fn call(&self, actor: &Actor, method: Method, uri: &str, body: &Value) -> Call {
        let call = self.app.call(method, uri).cookie(actor);
        if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        }
    }

    /// Gives the member of A another name.
    fn name(&self, name: &str) -> Call {
        let name = json!({ "display_name": name });
        self.call(&self.world.a.member, Method::PATCH, NAME, &name)
    }

    /// Sends the same twice with one key, and returns the second answer. The first has to succeed.
    async fn twice(&self, call: impl Fn() -> Call) -> Result<Answer> {
        let key = ChangeKey::generate();
        let first = call().key(key).send().await?;
        assert!(first.status.is_success(), "{first:?}");
        call().key(key).send().await
    }
}

const DONE: (u16, ApiErrorCode) = (409, ApiErrorCode::AlreadyDone);
const BAD: (u16, ApiErrorCode) = (400, ApiErrorCode::BadRequest);

#[tokio::test]
async fn a_key_is_one_uuid() -> Result<()> {
    let scene = Scene::new().await?;
    let good = ChangeKey::generate().0.to_string();
    for keys in [
        vec![String::new()],
        vec!["1".to_owned()],
        vec![format!("{{{good}}}")],
        vec![good.clone(), good.clone()],
    ] {
        let mut call = scene.name("New");
        for key in &keys {
            call = call.header(CHANGE_KEY, key.clone());
        }
        let answer = call.send().await?;
        assert_eq!(answer.refused_as()?, BAD, "{keys:?}");
        assert_eq!(answer.error()?.field.as_deref(), Some("Change-Key"));
    }
    let answer = scene.name("New").header(CHANGE_KEY, good.to_uppercase());
    assert_eq!(answer.send().await?.status, StatusCode::OK);
    // Written in another way it is the same key.
    let again = scene.name("New").header(CHANGE_KEY, good.replace('-', ""));
    assert_eq!(again.send().await?.refused_as()?, DONE);
    scene.db.close().await
}

/// Neither the second name nor anything else of another request is taken for what was done.
#[tokio::test]
async fn a_key_for_something_else_is_a_mistake_and_changes_nothing() -> Result<()> {
    let scene = Scene::new().await?;
    let key = ChangeKey::generate();
    let member = &scene.world.a.member;
    assert_eq!(scene.name("One").key(key).send().await?.status, 200);
    for other in [
        scene.name("Two"),
        scene.call(
            member,
            Method::PATCH,
            "/api/me?",
            &json!({ "display_name": "One" }),
        ),
        scene.call(member, Method::DELETE, "/api/me/sessions", &Value::Null),
    ] {
        let answer = other.key(key).send().await?;
        assert_eq!(answer.refused_as()?, BAD);
        assert!(answer.error()?.message.contains("another change"));
    }
    assert_eq!(scene.name("One").key(key).send().await?.refused_as()?, DONE);
    // Whatever only reads takes no notice of it.
    let me = scene.call(member, Method::GET, "/api/session", &Value::Null);
    let me: Value = me.key(key).send().await?.json()?;
    assert_eq!(me["me"]["display_name"], "One");
    scene.db.close().await
}

/// Two people can have the same key, and none of them learns of the other. Somebody who is not signed in and
/// sends the very same request can only have sent the first one too: a session may have ended by it.
#[tokio::test]
async fn nobody_is_told_about_a_key_of_somebody_else() -> Result<()> {
    let scene = Scene::new().await?;
    let key = ChangeKey::generate();
    assert_eq!(scene.name("One").key(key).send().await?.status, 200);
    let name = json!({ "display_name": "One" });
    let owner = &scene.world.a.owner;
    let theirs = scene.call(owner, Method::PATCH, NAME, &name).key(key);
    assert_eq!(theirs.send().await?.status, 200);
    for (sent, want) in [("One", DONE), ("Two", (401, ApiErrorCode::Unauthenticated))] {
        let body = json!({ "display_name": sent }).to_string();
        let nobody = scene.app.call(Method::PATCH, NAME).json(body);
        let answer = nobody.key(key).send().await?;
        assert_eq!(answer.refused_as()?, want, "{sent}");
        assert_eq!(answer.error()?.made, None);
    }
    // Nor does somebody who is signed in and may not do it: they cannot be who sent it.
    let (theirs, body) = (uri(&scene.world.a, "/groups"), json!({ "name": "Cooks" }));
    let make = |by| scene.call(by, Method::POST, &theirs, &body).key(key).send();
    assert_eq!(make(&scene.world.a.admin).await?.status, 201);
    let answer = make(&scene.world.outsider).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    scene.db.close().await
}

/// The first request can take away what the second one would need to get as far as its key.
#[tokio::test]
async fn whoever_is_refused_for_what_they_have_done_is_told_that_it_is_done() -> Result<()> {
    let scene = Scene::new().await?;
    let a = &scene.world.a;
    let id = |actor: &Actor| actor.id.0.to_string();

    let leaving = uri(a, &format!("/members/{}", id(&a.member)));
    let leave = || scene.call(&a.member, Method::DELETE, &leaving, &Value::Null);
    let second = scene.twice(leave).await?;
    assert_eq!((second.refused_as()?, second.error()?.made), (DONE, None));
    // Another request of theirs is refused as ever.
    let answer = leave().key(ChangeKey::generate()).send().await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));

    let role = uri(a, &format!("/members/{}", id(&a.admin)));
    let body = json!({ "role": "member" });
    let step_down = || scene.call(&a.admin, Method::PATCH, &role, &body);
    assert_eq!(scene.twice(step_down).await?.refused_as()?, DONE);

    let delete = format!("{}?confirm={}", uri(a, ""), a.slug);
    let delete = || scene.call(&a.owner, Method::DELETE, &delete, &Value::Null);
    assert_eq!(scene.twice(delete).await?.refused_as()?, DONE);
    scene.db.close().await
}

/// Whoever sends it again takes "not found" for the news that nothing was changed.
#[tokio::test]
async fn a_refusal_is_no_answer_while_nobody_can_look_whether_it_is_done() -> Result<()> {
    let scene = Scene::new().await?;
    let a = &scene.world.a;
    let leaving = uri(a, &format!("/members/{}", a.member.id.0));
    let key = ChangeKey::generate();
    let leave = || scene.call(&a.member, Method::DELETE, &leaving, &Value::Null);
    let left = leave().key(key).send().await?;
    assert!(left.status.is_success(), "{left:?}");
    // The database answers everything but this.
    for sql in [
        "ALTER TABLE done_changes RENAME TO kept_changes",
        "CREATE FUNCTION can_look() RETURNS boolean LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'No space left on device' USING ERRCODE = 'disk_full'; END $$",
        "CREATE VIEW done_changes AS SELECT * FROM kept_changes WHERE can_look()",
    ] {
        scene.db.run(sql, &[]).await?;
    }
    let again = leave().key(key).send().await?;
    assert_eq!(again.refused_as()?, (503, ApiErrorCode::Unavailable));
    for sql in [
        "DROP VIEW done_changes",
        "ALTER TABLE kept_changes RENAME TO done_changes",
    ] {
        scene.db.run(sql, &[]).await?;
    }
    assert_eq!(leave().key(key).send().await?.refused_as()?, DONE);
    scene.db.close().await
}

/// Somebody who makes an account with the link is in the sweep.
#[tokio::test]
async fn an_invite_that_was_accepted_by_somebody_who_is_signed_in_says_where_to() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, outsider) = (&scene.world.a, &scene.world.outsider);
    let body = json!({ "token": a.invite_token, "account": { "kind": "current" } });
    let accept = "/api/auth/invites/accept";
    let second = scene
        .twice(|| scene.call(outsider, Method::POST, accept, &body))
        .await?;
    assert_eq!(second.refused_as()?, DONE);
    let made = second.error()?.made.context("nothing was made")?;
    assert_eq!(made, Made::Workspace { workspace_id: a.id });
    scene.db.close().await
}

/// The key is read before the body is, and leaves the rules for that as they are.
#[tokio::test]
async fn a_request_with_a_key_has_the_limits_of_any_other() -> Result<()> {
    let scene = Scene::new().await?;
    let call = |body: String| {
        let call = scene.call(&scene.world.a.member, Method::PATCH, NAME, &Value::Null);
        call.json(body).key(ChangeKey::generate()).send()
    };
    let fits = call(" ".repeat(LIMIT)).await?;
    assert_eq!(fits.refused_as()?, BAD);
    // The second one is no longer than others, and would take a hundred times as much in memory.
    let many = format!("[{}1]", "1,".repeat(LIMIT / 4));
    for too_much in [" ".repeat(LIMIT + 1), many] {
        let answer = call(too_much).await?;
        assert_eq!(answer.refused_as()?, (413, ApiErrorCode::PayloadTooLarge));
    }
    scene.db.close().await
}

/// The account is only made by the first request, and nobody knows the second one's sender. Not even the
/// session of somebody else at the same browser hides that it is done.
#[tokio::test]
async fn whoever_makes_an_account_with_a_link_is_told_that_it_is_made() -> Result<()> {
    let db = TestDb::new().await?;
    let token = SetupToken::from_bytes(&[7; 32]);
    let hash = SecretHash::of(&token);
    Db::from_pool(db.pool().clone())
        .replace_setup_token(&hash)
        .await?;
    let app = App::new(&db);
    let claim = |workspace: &str| {
        let claim = json!({ "token": token.expose(), "email": "ana@example.org", "display_name": "Ana",
                            "password": "correct horse", "workspace_name": workspace });
        app.call(Method::POST, "/api/setup").json(claim.to_string())
    };
    let key = ChangeKey::generate();
    assert_eq!(claim("Family").key(key).send().await?.status, 201);
    assert_eq!(claim("Family").key(key).send().await?.refused_as()?, DONE);
    let conflict = (409, ApiErrorCode::Conflict);
    assert_eq!(
        claim("Other").key(key).send().await?.refused_as()?,
        conflict
    );
    assert_eq!(claim("Family").send().await?.refused_as()?, conflict);

    let world = World::create(&db).await?;
    let reset = json!({ "token": world.reset_token, "password": "battery staple" }).to_string();
    let reset = |by: &Actor| {
        let call = app
            .call(Method::POST, "/api/auth/password-reset")
            .cookie(by);
        call.json(reset.clone()).key(key).send()
    };
    assert_eq!(reset(&world.a.guest).await?.status, 200);
    assert_eq!(reset(&world.a.guest).await?.refused_as()?, DONE);
    db.close().await
}

/// Of a file only the size is known before it comes.
#[tokio::test]
async fn an_upload_is_told_from_another_by_its_name_and_size() -> Result<()> {
    let scene = Scene::new().await?;
    let a = &scene.world.a;
    let pages = PageWorld::create(&scene.db, a).await?;
    let files = uri(a, &format!("/pages/{}/files", pages.child.0));
    let send = |name: &str, bytes: &[u8]| {
        let call = scene
            .app
            .call(Method::POST, &format!("{files}?name={name}"));
        call.cookie(&a.member).bytes(bytes)
    };
    let key = ChangeKey::generate();
    let first = send("a.txt", b"soup").key(key).send().await?;
    assert_eq!(first.status, StatusCode::CREATED);
    let file: StoredFile = first.json()?;
    let second = send("a.txt", b"soup").key(key).send().await?;
    assert_eq!(second.refused_as()?, DONE);
    let made = Some(Made::File { file_id: file.id });
    assert_eq!(second.error()?.made, made);
    for (name, bytes) in [("b.txt", &b"soup"[..]), ("a.txt", b"stews")] {
        let other = send(name, bytes).key(key).send().await?;
        assert_eq!(other.refused_as()?, BAD, "{name}");
    }
    assert_eq!(
        scene.db.texts("SELECT name FROM files", &[]).await?.len(),
        1
    );
    scene.db.close().await
}

/// The page's room makes the change, and it is stored later with what others type. The name goes along.
#[tokio::test]
async fn text_is_added_once_however_often_it_is_sent() -> Result<()> {
    let mut scene = Scene::new().await?;
    scene.app = App::with_rooms(&scene.db).await?;
    let a = &scene.world.a;
    let pages = PageWorld::create(&scene.db, a).await?;
    let uri_of = |page: PageId, rest: &str| uri(a, &format!("/pages/{}/{rest}", page.0));
    let text = uri_of(pages.restricted, "markdown");
    let write = |body: Value| scene.call(&a.member, Method::PUT, &text, &body);
    let add = |line: &str| json!({ "mode": "append", "markdown": line });
    let bad = write(add("x")).header(CHANGE_KEY, "1");
    assert_eq!(bad.send().await?.refused_as()?, BAD);

    // The page is open, and nobody can save it for a while.
    let first = write(add("Bread")).send().await?;
    assert_eq!(first.status, StatusCode::OK);
    let id = pages.restricted.0.to_string();
    let args = [id.as_str()];
    let held = "SELECT wait_at_door() FROM (SELECT 1 FROM page_doc WHERE page_id = $1::uuid FOR UPDATE) AS page";
    scene.db.shut_door().await?;
    let held = scene.db.run(held, &args);

    let key = ChangeKey::generate();
    // The second comes while the first is on its way to the database, as from a proxy that has lost patience.
    let send = || write(add("Soup")).key(key).send();
    let later = async {
        scene.db.until_at_door(1).await?;
        let lets_go = async {
            // Neither is answered before the page is saved, and nothing says that its room has both.
            tokio::time::sleep(Duration::from_millis(800)).await;
            scene.db.open_door().await
        };
        let (one, two, ()) = tokio::try_join!(send(), send(), lets_go)?;
        anyhow::Ok((one, two))
    };
    let (_, (one, two)) = tokio::try_join!(held, later)?;
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let done = (409, ApiErrorCode::AlreadyDone);
    assert_eq!(send().await?.refused_as()?, done);
    let other = write(add("Stew")).key(key).send().await?;
    assert_eq!(other.refused_as()?, BAD);
    // Larger than what other routes take.
    let large = add(&"long ".repeat(400_000));
    let key = ChangeKey::generate();
    let first = write(large.clone()).key(key).send().await?;
    assert_eq!(first.status, StatusCode::OK);
    let again = write(large.clone()).key(key).send().await?;
    assert_eq!(again.refused_as()?, done);
    // Also for whoever was signed out by then, whose text is read by nobody.
    let nobody = |body: &Value| scene.app.call(Method::PUT, &text).json(body.to_string());
    let signed_out = nobody(&large).key(key).send().await?;
    assert_eq!(
        (signed_out.refused_as()?, signed_out.error()?.made),
        (done, None)
    );
    // Also for somebody who may not write there any more, or never could.
    let blocks = uri_of(pages.restricted, "body");
    let read = scene.call(&a.member, Method::GET, &blocks, &Value::Null);
    let read: Value = read.send().await?.json()?;
    assert_eq!(read["blocks"].as_array().context("no blocks")?.len(), 3);
    let other = nobody(&add("x")).key(key).send().await?;
    assert_eq!(other.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    scene.app.stop().await;
    scene.db.close().await
}

/// The page was as asked, so the first one changes nothing. The second would take away what others have typed since.
#[tokio::test]
async fn a_change_of_nothing_is_done_once_as_well() -> Result<()> {
    let mut scene = Scene::new().await?;
    scene.app = App::with_rooms(&scene.db).await?;
    let a = &scene.world.a;
    let pages = PageWorld::create(&scene.db, a).await?;
    let text = uri(a, &format!("/pages/{}/markdown", pages.restricted.0));
    let write = |body: Value| scene.call(&a.member, Method::PUT, &text, &body);
    let add = |line: &str| json!({ "mode": "append", "markdown": line });
    write(add("Open")).send().await?.json::<Value>()?;
    let key = ChangeKey::generate();
    let same = json!({ "mode": "replace", "markdown": "Open", "expected": null });
    let first = write(same.clone()).key(key).send().await?;
    assert_eq!(first.status, StatusCode::OK);
    write(add("Call Bob")).send().await?.json::<Value>()?;
    let again = write(same).key(key).send().await?;
    assert_eq!(again.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    let read = scene.call(&a.member, Method::GET, &text, &Value::Null);
    let read: Value = read.send().await?.json()?;
    assert_eq!(read["markdown"], "Open\n\nCall Bob\n");
    scene.app.stop().await;
    scene.db.close().await
}

/// A server is killed while it saves, and Postgres goes on for a moment. The same request comes to the next one: the
/// name is not there when it arrives, but it is when the page can be opened.
#[tokio::test]
async fn a_name_that_a_save_still_brings_is_found() -> Result<()> {
    let mut scene = Scene::new().await?;
    scene.app = App::with_rooms(&scene.db).await?;
    let a = scene.world.a.clone();
    let pages = PageWorld::create(&scene.db, &a).await?;
    let text = uri(&a, &format!("/pages/{}/markdown", pages.restricted.0));
    let soup = json!({ "mode": "append", "markdown": "Soup" });
    let key = ChangeKey::generate();
    let first = scene.call(&a.member, Method::PUT, &text, &soup);
    assert_eq!(first.key(key).send().await?.status, StatusCode::OK);
    scene.app.clone().stop().await;
    scene.app = App::new(&scene.db);
    // As if the end of that save were still to come.
    for sql in [
        "CREATE TABLE names_to_come AS SELECT * FROM done_changes",
        "DELETE FROM done_changes",
    ] {
        scene.db.run(sql, &[]).await?;
    }
    scene.app = App::with_rooms(&scene.db).await?;
    let id = pages.restricted.0.to_string();
    let args = [id.as_str()];
    let save = "WITH page AS MATERIALIZED (
                  SELECT 1 FROM page_doc WHERE page_id = $1::uuid FOR NO KEY UPDATE
                ), later AS MATERIALIZED (SELECT wait_at_door() FROM page)
                INSERT INTO done_changes SELECT names.* FROM names_to_come names, later";
    scene.db.shut_door().await?;
    let save = scene.db.run(save, &args);
    let again = async {
        scene.db.until_at_door(1).await?;
        let lets_go = async {
            // It waits for the page without a lock, so nothing says that it has come and looked for the name.
            tokio::time::sleep(Duration::from_millis(1200)).await;
            scene.db.open_door().await
        };
        let again = scene.call(&a.member, Method::PUT, &text, &soup).key(key);
        let (again, ()) = tokio::try_join!(again.send(), lets_go)?;
        anyhow::Ok(again)
    };
    let (stored, again) = tokio::try_join!(save, again)?;
    assert_eq!(stored, 1);
    assert_eq!(again.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    scene.app.stop().await;
    scene.db.close().await
}
