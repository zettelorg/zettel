//! What programs changed, for the person whose tokens they have, whichever way they came.

mod reads;
mod several;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ChangeKey, ParentRef, TokenActivity, TokenActivityPage,
    TokenReadsList, TokenScope, TokenVia,
};
use zettel_test_support::fixtures::{Actor, PageWorld, World};
use zettel_test_support::{Seen, TestDb, until_equal, until_found, until_seen, until_some};

use super::{Assistant, Told};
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
        Ok(answer.json::<TokenActivityPage>()?.items)
    }

    /// The same once every outcome is stored, which happens after the answers.
    async fn settled(&self, of: &Actor) -> Result<Vec<TokenActivity>> {
        until_some("every outcome is stored", async || {
            let entries = self.activity(of).await?;
            let stored = entries
                .iter()
                .all(|it| it.outcome != ActivityOutcome::Unknown);
            Ok(stored.then_some(entries))
        })
        .await
    }
}

const fn refused(code: ApiErrorCode) -> ActivityOutcome {
    ActivityOutcome::Refused { code }
}

/// The same four things over MCP and over REST: something new, a change, a refusal, and reading.
#[tokio::test]
async fn every_change_by_a_program_is_there_and_nothing_else_is() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let (root, closed) = (scene.pages.root, scene.pages.closed.id);
    let new = |title: &str| json!({ "parent_page_id": root, "title": title });
    let edit = json!({ "title": "Budget 2027" });
    let page = scene.pages.child.0.to_string();

    let made = assistant.call("create_page", new("By MCP")).await?.done()?;
    let change = json!({ "page_id": page, "title": edit["title"] });
    assistant.call("change_page", change).await?.done()?;
    assistant.call("list_spaces", json!({})).await?.done()?;
    let elsewhere = json!({ "page_ids": [page], "space_id": closed });
    let told = assistant.call("move_pages", elsewhere).await?;
    assert_eq!(told.code(), "not_found");
    let over = |method: Method, path: &str, body: Value| {
        let (app, token, uri) = (&scene.app, &token, uri(a, path));
        async move { send_with_token(app, token, method, &uri, body).await }
    };
    let by_rest = over(Method::POST, "/pages", new("By REST")).await?;
    let by_rest: Value = by_rest.json()?;
    over(Method::PATCH, &format!("/pages/{page}"), edit).await?;
    over(Method::GET, "/spaces", Value::Null).await?;
    let elsewhere = json!({ "space_id": closed });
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
    let (page, made, by_rest) = (Some(page.as_str()), &made["id"], &by_rest["id"]);
    assert_eq!(
        found,
        [
            (mcp, "create_page", made.as_str(), done),
            (mcp, "change_page", page, done),
            // The address names no page, but the request does.
            (mcp, "move_pages", page, refused(ApiErrorCode::NotFound)),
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
    let token = a.api_token(&scene.db, admin, TokenScope::Admin).await?;
    let add = json!({ "group_id": a.group, "user_id": a.guest.id });
    let assistant = Assistant::new(&scene.app, token);
    assistant.call("add_group_member", add).await?.done()?;
    let [line] = scene
        .settled(admin)
        .await?
        .try_into()
        .ok()
        .context("not one line")?;
    assert_eq!(line.subject, Some(a.guest.id.0.to_string()));
    scene.db.close().await
}

/// A token that only writes lets nobody else read a page by moving it. It is told what it can do instead, and the owner
/// of the token reads that it was tried.
#[tokio::test]
async fn a_move_to_other_readers_takes_a_token_that_shares_and_is_listed() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, owner) = (&scene.world.a, &scene.world.a.owner);
    let child = scene.pages.child;
    let to_the_guest = json!({ "page_ids": [child], "parent_page_id": scene.pages.extended });
    let writes = a.api_token(&scene.db, owner, TokenScope::Write).await?;
    let writes = Assistant::new(&scene.app, writes);
    let told = writes.call("move_pages", to_the_guest.clone()).await?;
    let Told::Refused(refused) = &told else {
        anyhow::bail!("it is moved: {told:?}");
    };
    assert_eq!(refused["code"], "forbidden");
    let message = refused["message"].as_str().unwrap_or_default();
    assert!(message.contains("the scope `full`"), "{message}");

    let shares = a.api_token(&scene.db, owner, TokenScope::Full).await?;
    let shares = Assistant::new(&scene.app, shares);
    let moved = shares.call("move_pages", to_the_guest).await?.done()?;
    let gained = moved["readers"][0]["change"]["gained"]["people"].as_array();
    assert!(gained.is_some_and(|it| !it.is_empty()), "{moved}");

    let lines = scene.settled(owner).await?;
    let lines: Vec<_> = lines
        .iter()
        .rev()
        .map(|it| (it.operation.as_str(), it.outcome))
        .collect();
    let expected = [
        ("move_pages", self::refused(ApiErrorCode::Forbidden)),
        ("move_pages", ActivityOutcome::Done),
    ];
    assert_eq!(lines, expected);
    scene.db.close().await
}

/// The line about a copy is about the copy: whoever undoes it must not put the original in the trash.
#[tokio::test]
async fn a_copy_is_named_and_not_what_it_was_made_from() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let original = scene.pages.child;
    let copy = json!({ "page_id": original, "subpages": "none" });
    let assistant = Assistant::new(&scene.app, &token);
    let by_mcp = assistant.call("duplicate_page", copy).await?.done()?;
    let uri = uri(a, &format!("/pages/{}/duplicate", original.0));
    let body = json!({ "subpages": "none" });
    let by_rest = send_with_token(&scene.app, &token, Method::POST, &uri, body).await?;
    let by_rest: Value = by_rest.json()?;

    let lines = scene.settled(member).await?;
    let subjects: Vec<_> = lines.iter().rev().map(|it| it.subject.clone()).collect();
    let made = |copied: &Value| copied["id"].as_str().map(str::to_owned);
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
    let edit = json!({ "title": "Budget 2027" });
    let name = json!({ "name": "Parents" });

    // A token that only reads, on a page: three times over REST, once as an AI client.
    let title = uri(a, &format!("/pages/{page}"));
    for _ in 0..3 {
        let answer =
            send_with_token(&scene.app, &reads, Method::PATCH, &title, edit.clone()).await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
    }
    let change = json!({ "page_id": page, "title": edit["title"] });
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
    let found = until_seen("every attempt is counted", async || {
        let found = scene.activity(member).await?;
        let attempts = found.iter().map(|it| it.attempts).sum::<u32>();
        Ok(if attempts == 6 {
            Seen::Yes(found)
        } else {
            Seen::NotYet(format!("{found:?}"))
        })
    })
    .await?;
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

/// A tool that runs others does not run what the list of its caller has, and one that only reads runs no change. No route
/// hears of such a call, and the owner of the token does: it is how a program goes around what they have allowed.
#[tokio::test]
async fn a_change_by_the_wrong_tool_is_listed_as_tried() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let page = scene.pages.child.0.to_string();
    let title = json!({ "page_id": page, "title": "Budget 2027" });
    let copy = json!({ "page_id": page, "subpages": "none" });
    let read = json!({ "page_id": page });
    for (runner, name, arguments) in [
        ("run_tool", "change_page", &title),
        ("run_tool", "change_page", &title),
        ("run_read_tool", "duplicate_page", &copy),
        // Nobody is told of what does not exist.
        ("run_tool", "paint_page", &read),
    ] {
        let outer = json!({ "name": name, "arguments": arguments });
        let told = assistant.call(runner, outer).await?;
        assert_eq!(told.code(), "bad_request", "{runner} {name}");
    }
    let refused = refused(ApiErrorCode::BadRequest);
    let (mcp, subject) = (TokenVia::Mcp, Some(page));
    let wanted = [
        ("change_page".to_owned(), mcp, 2, subject.clone(), refused),
        ("duplicate_page".to_owned(), mcp, 1, subject, refused),
    ];
    until_equal("every attempt is counted", &wanted.to_vec(), async || {
        let lines = scene.activity(member).await?;
        let mut lines: Vec<_> = lines
            .into_iter()
            .map(|it| (it.operation, it.via, it.attempts, it.subject, it.outcome))
            .collect();
        lines.sort_by(|one, other| one.0.cmp(&other.0));
        Ok(lines)
    })
    .await?;
    assert!(scene.activity(&a.owner).await?.is_empty());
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
    let app = App::apart(&scene.db).await?;
    for (method, uri, body) in [
        (Method::POST, uri(a, "/groups"), json!({ "name": "Cooks" })),
        (Method::PATCH, role, json!({ "role": "member" })),
    ] {
        let key = ChangeKey::generate();
        let bearer = format!("Bearer {token}");
        let send = || {
            let call = app.call(method.clone(), &uri).key(key);
            let call = call.header(header::AUTHORIZATION, bearer.clone());
            call.json(body.to_string()).send()
        };
        let first = send().await?;
        assert!(first.status.is_success(), "{first:?}");
        let second = send().await?;
        assert_eq!(second.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    }
    // What is written after an answer is written in no order, so a line of the second could come last: all
    // of it is written when that server has come to rest.
    app.settled().await;
    let lines = scene.activity(admin).await?;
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
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let full =
        "ALTER TABLE token_activity ADD CONSTRAINT full_disk CHECK (operation = '') NOT VALID";
    scene.db.run(full, &[]).await?;
    let page = json!({ "page_ids": [scene.pages.child] });
    let told = Assistant::new(&scene.app, &token)
        .call("trash_pages", page)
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

/// Nobody but the one who asks does anything in the database.
const AT_REST: &str = "SELECT 'yes' WHERE NOT EXISTS (
                         SELECT 1 FROM pg_stat_activity
                          WHERE datname = current_database() AND pid <> pg_backend_pid() AND state <> 'idle')";

/// Calls `trash_pages` while every change in a workspace has to wait, leaves once it is waiting, and comes back
/// when whatever it has left behind in the database is over.
async fn leave_half_way(scene: &Scene, assistant: &Assistant, page: Value) -> Result<()> {
    let hold = "DO $$ BEGIN PERFORM 1 FROM workspaces FOR UPDATE; PERFORM wait_at_door(); END $$";
    scene.db.shut_door().await?;
    let holding = async {
        scene.db.run(hold, &[]).await?;
        anyhow::Ok(())
    };
    let leaves = async {
        scene.db.until_at_door(1).await?;
        tokio::select! {
            told = assistant.call("trash_pages", page) => anyhow::bail!("it did not wait: {told:?}"),
            waiting = scene.db.until_waiting(1) => waiting?,
        }
        // Dropped by now, as when a client closes its connection.
        scene.db.open_door().await
    };
    tokio::try_join!(holding, leaves)?;
    // What waited for the lock has it now, and goes on or gives up.
    until_found(&scene.db, AT_REST).await?;
    let trashed = "SELECT id::text FROM pages WHERE id = $1::uuid AND trashed_at IS NOT NULL";
    let child = scene.pages.child.0.to_string();
    let trashed = scene.db.texts(trashed, &[&child]).await?;
    assert_eq!(trashed, [], "it was done all the same");
    Ok(())
}

/// A client that leaves half way has the line, and nobody says what became of it.
#[tokio::test]
async fn an_outcome_that_nobody_saw_stays_open() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let page = json!({ "page_ids": [scene.pages.child] });
    leave_half_way(&scene, &assistant, page).await?;
    let [line] = scene
        .activity(member)
        .await?
        .try_into()
        .ok()
        .context("not one line")?;
    assert_eq!(
        (line.operation.as_str(), line.outcome),
        ("trash_pages", ActivityOutcome::Unknown)
    );
    scene.db.close().await
}

/// Nothing else knows where a page was, once it is moved.
#[tokio::test]
async fn a_move_says_where_the_page_was_unless_that_is_hidden() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let (root, child, extended) = (scene.pages.root, scene.pages.child, scene.pages.extended);
    let team = scene.pages.team.id;
    let below = |page: zettel_api::PageId| json!({ "page_ids": [child], "parent_page_id": page });
    let to_the_top = json!({ "page_ids": [child], "space_id": team });
    assistant.call("move_pages", to_the_top).await?.done()?;
    assistant.call("move_pages", below(root)).await?.done()?;
    let refused = assistant.call("move_pages", below(child)).await?;
    assert_eq!(refused.code(), "conflict");
    let trash = json!({ "page_ids": [extended] });
    assistant.call("trash_pages", trash).await?.done()?;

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

/// The address of a change of several pages names none of them. If it is only one, the line is about that all the same, and
/// says how many there were otherwise.
#[tokio::test]
async fn a_line_about_several_pages_names_the_page_if_it_is_one() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let token = a.api_token(&scene.db, member, TokenScope::Write).await?;
    let assistant = Assistant::new(&scene.app, &token);
    let (root, child, extended) = (scene.pages.root, scene.pages.child, scene.pages.extended);
    let top = scene.pages.team.id;
    for (tool, arguments) in [
        (
            "move_pages",
            json!({ "page_ids": [child], "space_id": top }),
        ),
        (
            "move_pages",
            json!({ "page_ids": [child, extended], "space_id": top }),
        ),
        (
            "tag_pages",
            json!({ "page_ids": [child], "add": ["Garden"] }),
        ),
        ("trash_pages", json!({ "page_ids": [child, child] })),
        ("restore_pages", json!({ "page_ids": [child] })),
    ] {
        assistant.call(tool, arguments).await?.done()?;
    }
    let lines = scene.settled(member).await?;
    let lines: Vec<_> = (lines.iter().rev())
        .map(|it| {
            let about = (it.subject.clone(), it.page_count);
            (it.operation.as_str(), about, it.moved_from)
        })
        .collect();
    let one = (Some(child.0.to_string()), None);
    let was = Some(ParentRef::Page { page_id: root });
    let expected = [
        ("move_pages", one.clone(), was),
        ("move_pages", (None, Some(2)), None),
        ("tag_pages", one.clone(), None),
        ("trash_pages", one.clone(), None),
        ("restore_pages", one, None),
    ];
    assert_eq!(lines, expected);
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
    assert_eq!(newest.items.len(), 100);
    assert_eq!(newest.items[0].operation, "change_page_130");
    let next = newest.next.context("there is more")?;
    let rest = part(&format!("{first}?after={}", next.0)).await?;
    assert_eq!((rest.items.len(), rest.next), (30, None));
    assert_eq!(rest.items[29].operation, "change_page_1");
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
        anyhow::Ok(answer.json::<TokenReadsList>()?.items)
    };
    let [own] = reads(&a.member).await?.try_into().ok().context("not one")?;
    assert_eq!((own.token_id, own.pages, own.searches), (a.token, 1, 0));
    for other in [&a.owner, &a.admin, &a.guest] {
        assert!(reads(other).await?.is_empty());
        assert!(scene.activity(other).await?.is_empty());
    }
    scene.db.close().await
}
