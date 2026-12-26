//! What programs changed, for the person whose tokens they have, whichever way they came.

use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ChangeKey, ParentRef, TokenActivity, TokenActivityPage,
    TokenReads, TokenScope, TokenVia,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use super::{Assistant, trusted};
use crate::support::App;
use crate::tenancy::{send, send_with_token, uri, world};

struct Scene {
    db: TestDb,
    app: App,
    world: World,
    pages: PageWorld,
}

impl Scene {
    /// Without the lines that the pages come with.
    async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        db.run("DELETE FROM token_activity", &[]).await?;
        Ok(Self {
            db,
            app,
            world,
            pages,
        })
    }

    async fn activity(&self, of: &Actor) -> Result<Vec<TokenActivity>> {
        let uri = uri(&self.world.a, "/token-activity");
        let answer = send(&self.app, of, Method::GET, &uri, Value::Null).await?;
        Ok(answer.json::<TokenActivityPage>()?.entries)
    }

    /// The same once every outcome is stored, which happens after the answers.
    async fn settled(&self, of: &Actor) -> Result<Vec<TokenActivity>> {
        for _ in 0..200 {
            let entries = self.activity(of).await?;
            if entries
                .iter()
                .all(|it| it.outcome != ActivityOutcome::Unknown)
            {
                return Ok(entries);
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        anyhow::bail!("some outcomes are never stored")
    }
}

const fn refused(code: ApiErrorCode) -> ActivityOutcome {
    ActivityOutcome::Refused { code }
}

/// The same four things over MCP and over REST: something new, a change, a refusal, and reading. A program
/// that only asks what the line would be has changed nothing.
#[tokio::test]
async fn every_change_by_a_program_is_there_and_nothing_else_is() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = trusted(&scene.db, a, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let (root, closed) = (scene.pages.root, scene.pages.closed.id);
    let new = |title: &str| {
        json!({ "parent": { "in": "page", "page_id": root }, "order": { "to": "last" },
                "title": title, "icon": null })
    };
    let edit = json!({ "edit": "set_title", "title": "Budget 2027" });
    let page = scene.pages.child.0.to_string();

    let made = assistant
        .insist("create_page", new("By MCP"))
        .await?
        .done()?;
    let change = json!({ "page_id": page, "body": edit });
    assistant.insist("change_page", change).await?.done()?;
    assistant.call("list_spaces", json!({})).await?.done()?;
    let elsewhere = json!({ "page_id": page, "parent": { "in": "space", "space_id": closed },
                            "order": { "to": "last" } });
    let told = assistant.insist("move_page", elsewhere.clone()).await?;
    assert_eq!(told.code(), "not_found");
    let over = |method: Method, path: &str, body: Value| {
        let (app, token, uri) = (&scene.app, &token, uri(a, path));
        async move { send_with_token(app, token, method, &uri, body).await }
    };
    let by_rest = over(Method::POST, "/pages", new("By REST")).await?;
    let by_rest: Value = by_rest.json()?;
    over(Method::PATCH, &format!("/pages/{page}"), edit).await?;
    over(Method::GET, "/spaces", Value::Null).await?;
    let mut elsewhere = elsewhere;
    elsewhere["access_change"] = "ask".into();
    let refusal = over(Method::POST, &format!("/pages/{page}/move"), elsewhere).await?;
    assert_eq!(refusal.status, StatusCode::NOT_FOUND);
    let nonsense = over(Method::PATCH, &format!("/pages/{page}"), json!({})).await?;
    assert_eq!(nonsense.status, StatusCode::BAD_REQUEST);

    let found = scene.settled(member).await?;
    let found: Vec<_> = found
        .iter()
        .rev()
        .map(|it| {
            (
                it.via,
                it.operation.as_str(),
                it.subject.as_deref(),
                it.outcome,
            )
        })
        .collect();
    let (mcp, rest, done) = (TokenVia::Mcp, TokenVia::Rest, ActivityOutcome::Done);
    let (page, made, by_rest) = (
        Some(page.as_str()),
        &made["node"]["id"],
        &by_rest["node"]["id"],
    );
    assert_eq!(
        found,
        [
            (mcp, "create_page", made.as_str(), done),
            (mcp, "change_page", page, done),
            (mcp, "move_page", page, refused(ApiErrorCode::NotFound)),
            (rest, "create_page", by_rest.as_str(), done),
            (rest, "change_page", page, done),
            (rest, "move_page", page, refused(ApiErrorCode::NotFound)),
            (rest, "change_page", page, refused(ApiErrorCode::BadRequest)),
        ]
    );
    assert!(
        scene.activity(&a.owner).await?.is_empty(),
        "somebody else sees it"
    );
    scene.db.close().await
}

/// Of several ids in a path the last one says most.
#[tokio::test]
async fn a_line_is_about_the_person_who_goes_into_a_group() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, admin) = (&scene.world.a, &scene.world.a.admin);
    let token = trusted(&scene.db, a, admin, TokenScope::Admin).await?;
    let add = json!({ "group_id": a.group, "user_id": a.guest.id });
    let assistant = Assistant::new(&scene.app, token);
    assistant.insist("add_group_member", add).await?.done()?;
    let [line] = scene
        .settled(admin)
        .await?
        .try_into()
        .ok()
        .context("not one line")?;
    assert_eq!(line.subject, Some(a.guest.id.0.to_string()));
    scene.db.close().await
}

/// One route is two tools, and only one of them lets other people read the page.
#[tokio::test]
async fn a_change_of_who_can_read_a_page_is_called_that() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, owner) = (&scene.world.a, &scene.world.a.owner);
    let token = trusted(&scene.db, a, owner, TokenScope::Full).await?;
    let parent = json!({ "in": "page", "page_id": scene.pages.extended });
    let to_the_guest =
        json!({ "page_id": scene.pages.child, "parent": parent, "order": { "to": "last" } });
    let assistant = Assistant::new(&scene.app, token);
    let tool = "move_page_changing_access";
    assistant.insist(tool, to_the_guest).await?.done()?;
    let [line] = scene
        .settled(owner)
        .await?
        .try_into()
        .ok()
        .context("not one line")?;
    assert_eq!(line.operation, tool);
    scene.db.close().await
}

/// The line about a copy is about the copy: whoever undoes it must not put the original in the trash.
#[tokio::test]
async fn a_copy_is_named_and_not_what_it_was_made_from() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = trusted(&scene.db, a, member, TokenScope::Write).await?;
    let original = scene.pages.child;
    let copy = json!({ "page_id": original, "subpages": "none" });
    let assistant = Assistant::new(&scene.app, &token);
    let by_mcp = assistant.insist("duplicate_page", copy).await?.done()?;
    let uri = uri(a, &format!("/pages/{}/duplicate", original.0));
    let body = json!({ "subpages": "none" });
    let by_rest = send_with_token(&scene.app, &token, Method::POST, &uri, body).await?;
    let by_rest: Value = by_rest.json()?;

    let lines = scene.settled(member).await?;
    let subjects: Vec<_> = lines.iter().rev().map(|it| it.subject.clone()).collect();
    let made = |copied: &Value| copied["page"]["node"]["id"].as_str().map(str::to_owned);
    assert!(made(&by_mcp).is_some(), "{by_mcp}");
    assert_eq!(subjects, [made(&by_mcp), made(&by_rest)]);
    assert!(!subjects.contains(&Some(original.0.to_string())));
    scene.db.close().await
}

/// A change beyond what a token may do, or where it may go, is what its owner most wants to see: it has a
/// line, over MCP and otherwise, though nothing was begun. Trying again adds to the line.
#[tokio::test]
async fn what_a_token_may_not_do_is_listed_as_tried() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let reads = a.api_token(&scene.db, member, TokenScope::Read).await?;
    let space = scene.pages.team.id;
    let confined = a
        .space_token(&scene.db, member, TokenScope::Write, space)
        .await?;
    let page = scene.pages.child.0.to_string();
    let edit = json!({ "edit": "set_title", "title": "Budget 2027" });
    let name = json!({ "name": "Parents" });

    // A token that only reads, on a page: three times over REST, once as an AI client.
    let title = uri(a, &format!("/pages/{page}"));
    for _ in 0..3 {
        let answer =
            send_with_token(&scene.app, &reads, Method::PATCH, &title, edit.clone()).await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
    }
    let change = json!({ "page_id": page, "body": edit });
    let told = Assistant::new(&scene.app, &reads)
        .call("change_page", change)
        .await?;
    assert_eq!(told.code(), "forbidden");
    // One for a single space, on what is not in any space. And its owner is no admin.
    let groups = uri(a, "/groups");
    for token in [&confined, &reads] {
        let answer =
            send_with_token(&scene.app, token, Method::POST, &groups, name.clone()).await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
    }
    // Reading what it may not read is refused and not listed, like all reading.
    let log = uri(a, "/audit");
    let log = send_with_token(&scene.app, &reads, Method::GET, &log, Value::Null).await?;
    assert_eq!(log.status, StatusCode::FORBIDDEN);
    // Nor is a person at a browser, whose attempts are nobody's program.
    let guest = &a.guest;
    let refused = send(&scene.app, guest, Method::POST, &groups, name).await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    let forbidden = ActivityOutcome::Refused {
        code: ApiErrorCode::Forbidden,
    };
    let mcp = TokenVia::Mcp;
    let mut found = Vec::new();
    for _ in 0..200 {
        found = scene.activity(member).await?;
        if found.iter().map(|it| it.attempts).sum::<u32>() == 6 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let mut lines: Vec<_> = found
        .iter()
        .map(|it| {
            assert_eq!(it.outcome, forbidden);
            let subject = it.subject.as_deref();
            (it.operation.as_str(), it.via == mcp, it.attempts, subject)
        })
        .collect();
    lines.sort_unstable();
    let mut wanted = [
        ("change_page", false, 3, Some(page.as_str())),
        ("change_page", true, 1, Some(page.as_str())),
        // Two tokens, so two lines.
        ("create_group", false, 1, None),
        ("create_group", false, 1, None),
    ];
    wanted.sort_unstable();
    assert_eq!(lines, wanted);
    assert!(
        scene.activity(&a.owner).await?.is_empty(),
        "somebody else sees it"
    );
    scene.db.close().await
}

/// The first request has its line. The second is no change and no refusal, also where the first one took away
/// what the token would need to be let in again.
#[tokio::test]
async fn a_change_that_comes_twice_is_listed_once() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, admin) = (&scene.world.a, &scene.world.a.admin);
    let token = a.api_token(&scene.db, admin, TokenScope::Admin).await?;
    let role = uri(a, &format!("/members/{}", admin.id.0));
    for (method, uri, body) in [
        (Method::POST, uri(a, "/groups"), json!({ "name": "Cooks" })),
        (Method::PATCH, role, json!({ "role": "member" })),
    ] {
        let key = ChangeKey::generate();
        let bearer = format!("Bearer {token}");
        let send = || {
            let call = scene.app.call(method.clone(), &uri).key(key);
            let call = call.header(header::AUTHORIZATION, bearer.clone());
            call.json(body.to_string()).send()
        };
        let first = send().await?;
        assert!(first.status.is_success(), "{first:?}");
        let second = send().await?;
        assert_eq!(second.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    }
    // What is written after an answer is written in no order, so a line of the second could come last.
    let mut lines = Vec::new();
    for _ in 0..200 {
        lines = scene.activity(admin).await?;
        if lines.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    lines = scene.activity(admin).await.unwrap_or(lines);
    let found: Vec<_> = lines
        .iter()
        .map(|it| (it.operation.as_str(), it.outcome))
        .collect();
    let done = ActivityOutcome::Done;
    assert_eq!(
        found,
        [("change_member_role", done), ("create_group", done)]
    );
    scene.db.close().await
}

/// Without the line there is no change: whoever could stop the one could hide the other.
#[tokio::test]
async fn what_cannot_be_written_down_does_not_happen() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = trusted(&scene.db, a, member, TokenScope::Write).await?;
    let full =
        "ALTER TABLE token_activity ADD CONSTRAINT full_disk CHECK (operation = '') NOT VALID";
    scene.db.run(full, &[]).await?;
    let page = json!({ "page_id": scene.pages.child });
    let told = Assistant::new(&scene.app, &token)
        .call("trash_page", page)
        .await?;
    assert_eq!(told.code(), "internal");
    let uri = uri(a, &format!("/pages/{}/trash", scene.pages.child.0));
    let answer = send_with_token(&scene.app, &token, Method::POST, &uri, Value::Null).await?;
    assert_eq!(answer.refused_as()?, (500, ApiErrorCode::Internal));
    let trashed = "SELECT id::text FROM pages WHERE id = $1::uuid AND trashed_at IS NOT NULL";
    let child = scene.pages.child.0.to_string();
    assert_eq!(scene.db.texts(trashed, &[&child]).await?, []);
    // Reading goes on.
    let told = Assistant::new(&scene.app, &token)
        .call("list_spaces", json!({}))
        .await?;
    assert_eq!(told.code(), "done");
    scene.db.close().await
}

/// Calls `trash_page` while every change in a workspace has to wait, and leaves once it is waiting.
async fn leave_half_way(scene: &Scene, assistant: &Assistant, page: Value) -> Result<()> {
    let hold = "DO $$ BEGIN
                  PERFORM 1 FROM workspaces FOR UPDATE;
                  WHILE NOT EXISTS (SELECT FROM pg_class WHERE relname = 'has_left') LOOP
                    PERFORM pg_sleep(0.01);
                  END LOOP;
                END $$";
    let holds = "SELECT pid::text FROM pg_stat_activity
                  WHERE datname = current_database() AND wait_event = 'PgSleep'";
    let waits = "SELECT pid::text FROM pg_stat_activity
                  WHERE datname = current_database() AND wait_event_type = 'Lock'";
    let leaves = async {
        some(&scene.db, holds).await?;
        tokio::select! {
            told = assistant.call("trash_page", page) => anyhow::bail!("it did not wait: {told:?}"),
            waiting = some(&scene.db, waits) => waiting?,
        }
        // Dropped by now, as when a client closes its connection.
        scene.db.run("CREATE TABLE has_left ()", &[]).await
    };
    tokio::try_join!(scene.db.run(hold, &[]), leaves)?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let trashed = "SELECT id::text FROM pages WHERE id = $1::uuid AND trashed_at IS NOT NULL";
    let child = scene.pages.child.0.to_string();
    let trashed = scene.db.texts(trashed, &[&child]).await?;
    assert_eq!(trashed, [], "it was done all the same");
    Ok(())
}

/// Returns once the question finds something, however slow the machine is.
async fn some(db: &TestDb, question: &'static str) -> Result<()> {
    let found = async {
        while db.texts(question, &[]).await?.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        anyhow::Ok(())
    };
    let limit = Duration::from_secs(20);
    tokio::time::timeout(limit, found).await.context(question)?
}

/// A client that leaves half way has the line, and nobody says what became of it.
#[tokio::test]
async fn an_outcome_that_nobody_saw_stays_open() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = trusted(&scene.db, a, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    // Not a question, whether it is the right line or not.
    let page = json!({ "page_id": scene.pages.child, "destination": "To the trash" });
    leave_half_way(&scene, &assistant, page).await?;
    let [line] = scene
        .activity(member)
        .await?
        .try_into()
        .ok()
        .context("not one line")?;
    assert_eq!(
        (line.operation.as_str(), line.outcome),
        ("trash_page", ActivityOutcome::Unknown)
    );
    scene.db.close().await
}

/// Nothing can have happened then, so nobody has to wonder.
#[tokio::test]
async fn a_question_that_nobody_waited_for_is_not_listed() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = trusted(&scene.db, a, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let page = json!({ "page_id": scene.pages.child });
    leave_half_way(&scene, &assistant, page).await?;
    assert!(scene.activity(member).await?.is_empty());
    scene.db.close().await
}

/// Nothing else knows where a page was, once it is moved.
#[tokio::test]
async fn a_move_says_where_the_page_was_unless_that_is_hidden() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = trusted(&scene.db, a, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let (root, child, extended) = (scene.pages.root, scene.pages.child, scene.pages.extended);
    let team = scene.pages.team.id;
    let to = |page: zettel_api::PageId, parent: Value| json!({ "page_id": page, "parent": parent, "order": { "to": "last" } });
    let top = json!({ "in": "space", "space_id": team });
    let below = |page: zettel_api::PageId| json!({ "in": "page", "page_id": page });
    assistant
        .insist("move_page", to(child, top.clone()))
        .await?
        .done()?;
    assistant
        .insist("move_page", to(child, below(root)))
        .await?
        .done()?;
    let refused = assistant
        .insist("move_page", to(child, below(child)))
        .await?;
    assert_eq!(refused.code(), "conflict");
    let trash = json!({ "page_id": extended });
    assistant.insist("trash_page", trash).await?.done()?;

    let from = async || {
        let entries = scene.settled(member).await?;
        anyhow::Ok(entries.iter().map(|it| it.moved_from).collect::<Vec<_>>())
    };
    let was_below = Some(ParentRef::Page { page_id: root });
    let was_on_top = Some(ParentRef::Space { space_id: team });
    assert_eq!(from().await?, [None, None, was_on_top, was_below]);

    // Somebody takes away the page that it was below, and the space.
    let hide = "WITH list AS (
                  INSERT INTO access_lists (workspace_id, id, space_id, page_id)
                  SELECT workspace_id, gen_random_uuid(), space_id, id FROM pages WHERE id = $1::uuid
                  RETURNING id, page_id
                ) UPDATE pages p SET access_list_id = list.id FROM list WHERE p.id = list.page_id";
    scene
        .db
        .run("ALTER TABLE pages DISABLE TRIGGER USER", &[])
        .await?;
    scene
        .db
        .run("ALTER TABLE access_lists DISABLE TRIGGER USER", &[])
        .await?;
    scene.db.run(hide, &[&root.0.to_string()]).await?;
    assert_eq!(from().await?, [None, None, was_on_top, None]);
    scene.db.run("DELETE FROM access_grants", &[]).await?;
    assert_eq!(from().await?, [None; 4]);
    scene.db.close().await
}

/// The newest hundred, and then the rest.
#[tokio::test]
async fn the_list_comes_in_parts() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let fill = "INSERT INTO token_activity
                    (workspace_id, id, user_id, token_id, token_name, via, operation, outcome)
                SELECT $1::uuid, uuidv7(make_interval(secs => n)), $2::uuid, $3::uuid, 'Script', 'rest',
                       'change_page_' || n, 'done' FROM generate_series(1, 130) AS n";
    let ids = [a.id.0, member.id.0, a.token.0].map(|id| id.to_string());
    scene.db.run(fill, &[&ids[0], &ids[1], &ids[2]]).await?;
    let first = uri(a, "/token-activity");
    let part = async |uri: &str| {
        let answer = send(&scene.app, member, Method::GET, uri, Value::Null).await?;
        answer.json::<TokenActivityPage>()
    };
    let newest = part(&first).await?;
    assert_eq!(newest.entries.len(), 100);
    assert_eq!(newest.entries[0].operation, "change_page_130");
    let next = newest.next.context("there is more")?;
    let rest = part(&format!("{first}?before={}", next.0)).await?;
    assert_eq!((rest.entries.len(), rest.next), (30, None));
    assert_eq!(rest.entries[29].operation, "change_page_1");
    scene.db.close().await
}

/// How much was read is for the same person, and for nobody else.
#[tokio::test]
async fn only_the_owner_of_a_token_sees_how_much_it_read() -> Result<()> {
    let scene = Scene::new().await?;
    let a = &scene.world.a;
    let reads = async |of: &Actor| {
        let uri = uri(a, "/token-reads");
        let answer = send(&scene.app, of, Method::GET, &uri, Value::Null).await?;
        answer.json::<Vec<TokenReads>>()
    };
    let [own] = reads(&a.member).await?.try_into().ok().context("not one")?;
    assert_eq!((own.token_id, own.pages, own.searches), (a.token, 1, 0));
    for other in [&a.owner, &a.admin, &a.guest] {
        assert!(reads(other).await?.is_empty());
        assert!(scene.activity(other).await?.is_empty());
    }
    scene.db.close().await
}
