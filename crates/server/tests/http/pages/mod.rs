//! The tree, single pages and the trash, as a client sees them. What each may do is tested with the
//! database, in `crates/db/tests/db/tree`.

mod parts;
mod several;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ChangedPage, DuplicatedPage, MovedPage, Page, PageId, PageNodeList, PageState,
    PageTree, Placement, RestorePlace, TokenScope, TrashPart, TreeItem, TreePage,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use crate::mcp::Assistant;
use crate::support::{Answer, App};

struct Stage {
    db: TestDb,
    app: App,
    world: World,
    pages: PageWorld,
}

impl Stage {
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

    /// A request about workspace A by somebody at a browser. `null` sends no body.
    async fn send(&self, who: &Actor, method: Method, rest: &str, body: Value) -> Result<Answer> {
        let uri = format!("/api/workspaces/{}{rest}", self.world.a.id.0);
        let call = self.app.call(method, &uri).cookie(who);
        let call = if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        };
        call.send().await
    }

    async fn get(&self, who: &Actor, rest: &str) -> Result<Answer> {
        self.send(who, Method::GET, rest, Value::Null).await
    }

    async fn post(&self, who: &Actor, rest: &str, body: Value) -> Result<Answer> {
        self.send(who, Method::POST, rest, body).await
    }
}

fn path(page: PageId, rest: &str) -> String {
    format!("/pages/{}{rest}", page.0)
}

/// One page, from when it is made until it is gone.
#[tokio::test]
async fn a_page_is_made_changed_moved_copied_trashed_restored_and_deleted() -> Result<()> {
    let stage = Stage::new().await?;
    let (owner, pages) = (&stage.world.a.owner, &stage.pages);
    let new = json!({
        "parent_page_id": pages.root, "position": "first", "title": "Fish", "icon": "\u{1f41f}",
    });
    let made = stage.post(owner, "/pages", new).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: Page = made.json()?;
    let page = made.id;
    let at = path(page, "");
    let seen = stage.get(owner, &at).await?;
    assert_eq!(seen.json::<Page>()?, made);

    let edit = json!({ "title": "Whales" });
    let edited = stage.send(owner, Method::PATCH, &at, edit);
    let edited: ChangedPage = edited.await?.json()?;
    assert_eq!(edited.title.as_str(), "Whales");
    let was = edited.was.context("it had another title")?;
    let undo = json!({ "title": "Fish", "expected_titles": ["Whales"] });
    assert_eq!(json!(was), undo);

    let to = json!({ "space_id": pages.team.id, "access_change": "ask" });
    let moved = stage.post(owner, &path(page, "/move"), to).await?;
    let moved: MovedPage = moved.json()?;
    assert_eq!(moved.placement(), Placement::Root);
    let was = json!({ "parent_page_id": pages.root, "position": "first" });
    assert_eq!(json!(moved.was), was);

    let copied = json!({ "subpages": "all" });
    let copied = stage.post(owner, &path(page, "/duplicate"), copied).await?;
    assert_eq!(copied.status, StatusCode::CREATED);
    let copied = copied.json::<DuplicatedPage>()?;
    assert_eq!(copied.title.as_str(), "Whales (copy)");

    let to_trash = path(page, "/trash");
    let trashed = stage.post(owner, &to_trash, Value::Null);
    let trashed: Page = trashed.await?.json()?;
    assert_eq!(trashed.id, page);
    let is_trashed = matches!(trashed.state, PageState::Trashed { .. });
    assert!(is_trashed, "{trashed:?}");
    let trash: TrashPart = stage.get(owner, "/trash").await?.json()?;
    let first = trash.items.first().context("the trash is empty")?;
    assert_eq!((first.id, first.restore), (page, RestorePlace::Original));

    let back = path(page, "/restore");
    let restored = stage.post(owner, &back, json!({})).await?;
    let restored: MovedPage = restored.json()?;
    // It is where it was, so there is nothing to say about before.
    assert_eq!((restored.state, restored.was), (PageState::Live, None));
    let live = stage.send(owner, Method::DELETE, &at, Value::Null);
    assert_eq!(live.await?.refused_as()?, (409, ApiErrorCode::Conflict));
    stage.post(owner, &to_trash, Value::Null).await?;
    let deleted = stage.send(owner, Method::DELETE, &at, Value::Null);
    assert_eq!(deleted.await?.status, StatusCode::NO_CONTENT);
    let gone = stage.get(owner, &at).await?;
    assert_eq!(gone.refused_as()?, (404, ApiErrorCode::NotFound));

    let tree: TreePage = stage.get(owner, "/tree").await?.json()?;
    let ids: Vec<PageId> = tree.items.iter().map(|page| page.id).collect();
    assert!(ids.contains(&copied.id) && !ids.contains(&page), "{ids:?}");
    stage.db.close().await
}

/// The tree of a space for a browser, and the same for a model, which gets it as a text.
#[tokio::test]
async fn the_tree_of_a_space_is_a_list_and_for_a_model_a_text() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let query = format!("?space_id={}&depth=2&limit=2", pages.team.id.0);
    let tree = stage.get(&a.owner, &format!("/page-tree{query}")).await?;
    let tree: PageTree = tree.json()?;
    let ids: Vec<_> = tree.items.iter().map(TreeItem::id).collect();
    let expected = [pages.team.id.into(), pages.root.into()];
    assert_eq!((ids.as_slice(), tree.next), (expected.as_slice(), None));

    let token = a.api_token(&stage.db, &a.owner, TokenScope::Read).await?;
    let assistant = Assistant::new(&App::for_ai_clients(&stage.db), token);
    let ask = async |asked| {
        let told = assistant.call_through(Some("run_read_tool"), "get_page_tree", asked);
        told.await?.done()
    };
    let (team, root, child) = (pages.team.id.0, pages.root.0, pages.child.0);
    // There was room for one of the two pages below `Plan`, so there is none of them.
    let told = ask(json!({ "space_id": team, "limit": 2 })).await?;
    let text = format!("General [space {team}]\n  Plan [{root}] +2");
    assert_eq!(told, json!({ "tree": text, "next": null }));
    // Alone it is a list that is too long, and goes on behind what is shown.
    let told = ask(json!({ "page_ids": [root], "limit": 1 })).await?;
    let text = format!("Plan [{root}] first 1 of 2\n  Budget [{child}]");
    assert_eq!(told["tree"], text);
    let told = ask(json!({ "after": told["next"], "limit": 1 })).await?;
    let text = format!("  Notes for Gus [{}]", pages.extended.0);
    assert_eq!(told, json!({ "tree": text, "next": null }));

    let nowhere = format!("/page-tree?after=below_{}_a0", PageId::generate().0);
    let refused = stage.get(&a.owner, &nowhere).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(refused.error()?.field.as_deref(), Some("after"));
    let both = format!(
        "/page-tree?space_id={}&page_ids={}",
        pages.team.id.0, pages.root.0
    );
    let refused = stage.get(&a.owner, &both).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(refused.error()?.field.as_deref(), Some("space_id"));
    stage.db.close().await
}

#[tokio::test]
async fn every_refusal_has_its_own_code() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let empty =
        |access_change: &str| json!({ "space_id": pages.empty.id, "access_change": access_change });
    let below = |page: PageId| json!({ "parent_page_id": page, "access_change": "ask" });
    let child = path(pages.child, "/move");
    let restore = path(pages.trashed_child, "/restore");
    for (who, route, body, refused) in [
        (
            &a.owner,
            &child,
            empty("ask"),
            (409, ApiErrorCode::AccessWouldChange),
        ),
        (
            &a.owner,
            &child,
            below(pages.child),
            (409, ApiErrorCode::Conflict),
        ),
        (
            &a.owner,
            &child,
            below(pages.trashed),
            (409, ApiErrorCode::PageTrashed),
        ),
        (
            &a.owner,
            &child,
            json!({ "after_page_id": pages.orphaned }),
            (400, ApiErrorCode::BadRequest),
        ),
        (
            &a.member,
            &child,
            empty("accept"),
            (404, ApiErrorCode::NotFound),
        ),
        (
            &a.member,
            &path(pages.shared, "/duplicate"),
            json!({ "subpages": "none" }),
            (403, ApiErrorCode::Forbidden),
        ),
        (
            &a.owner,
            &restore,
            json!({}),
            (409, ApiErrorCode::ParentTrashed),
        ),
        (
            &a.member,
            &path(pages.child, "/restore"),
            json!({}),
            (409, ApiErrorCode::Conflict),
        ),
        (
            &a.guest,
            &path(pages.extended, "/trash"),
            Value::Null,
            (403, ApiErrorCode::Forbidden),
        ),
    ] {
        let answer = stage.post(who, route, body.clone()).await?;
        assert_eq!(answer.refused_as()?, refused, "{route} {body}");
    }
    stage.db.close().await
}

/// Two fields that say where, a position in nothing, and nothing at all: the answer names the field and says what to do.
#[tokio::test]
async fn a_place_that_is_said_wrong_names_the_field() -> Result<()> {
    let stage = Stage::new().await?;
    let (owner, pages) = (&stage.world.a.owner, &stage.pages);
    let page = pages.root;
    for (route, body, field) in [
        (
            "/pages".to_owned(),
            json!({ "title": "x" }),
            "parent_page_id",
        ),
        (path(pages.child, "/move"), json!({}), "parent_page_id"),
        (
            path(pages.child, "/move"),
            json!({ "parent_page_id": page, "space_id": pages.team.id }),
            "space_id",
        ),
        (
            path(pages.child, "/move"),
            json!({ "after_page_id": page, "position": "first" }),
            "position",
        ),
        (
            path(pages.trashed, "/restore"),
            json!({ "position": "first" }),
            "position",
        ),
        // What an older client sends, and a name that is nearly right.
        (
            path(pages.child, "/move"),
            json!({ "parent": { "in": "page", "page_id": page } }),
            "parent",
        ),
        (
            path(pages.child, "/move"),
            json!({ "parent_pageid": page }),
            "parent_pageid",
        ),
    ] {
        let answer = stage.post(owner, &route, body.clone()).await?;
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
        let refused: zettel_api::ApiErrorBody = serde_json::from_slice(&answer.body)?;
        assert_eq!(refused.field.as_deref(), Some(field), "{route} {body}");
        assert!(refused.message.contains("`parent_page_id`") || field == "position");
    }
    let still = stage.get(owner, &path(pages.child, "")).await?;
    let parent_id = page;
    let still = still.json::<Page>()?.placement();
    assert_eq!(still, Placement::Child { parent_id });
    stage.db.close().await
}

/// Whoever drops a page beside another one need not know what that one is in.
#[tokio::test]
async fn a_page_goes_beside_another_one() -> Result<()> {
    let stage = Stage::new().await?;
    let (owner, pages) = (&stage.world.a.owner, &stage.pages);
    let new = json!({ "title": "Beside", "before_page_id": pages.child });
    let made = stage.post(owner, "/pages", new).await?;
    assert_eq!(made.status, StatusCode::CREATED, "{made:?}");
    let made = made.json::<Page>()?;
    let parent_id = pages.root;
    assert_eq!(made.placement(), Placement::Child { parent_id });
    let up = json!({ "after_page_id": pages.root });
    let moved = stage.post(owner, &path(made.id, "/move"), up).await?;
    let moved: MovedPage = moved.json()?;
    assert_eq!(moved.placement(), Placement::Root);
    let was = json!({ "parent_page_id": pages.root, "position": "first" });
    assert_eq!(json!(moved.was), was);
    stage.db.close().await
}

#[tokio::test]
async fn pages_are_asked_for_by_up_to_a_hundred_ids() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, pages) = (&stage.world.a.member, &stage.pages);
    let ids = |count| {
        let unknown = (1..count).map(|_| PageId::generate().0.to_string());
        let ids: Vec<String> = unknown.chain([pages.root.0.to_string()]).collect();
        format!("/pages?ids={}", ids.join(","))
    };
    let found = stage
        .get(member, &ids(100))
        .await?
        .json::<PageNodeList>()?
        .items;
    let found: Vec<PageId> = found.iter().map(|page| page.id).collect();
    assert_eq!(found, [pages.root]);
    for bad in [&ids(101), "/pages?ids=", "/pages"] {
        let refused = stage.get(member, bad).await?.refused_as()?;
        assert_eq!(refused, (400, ApiErrorCode::BadRequest));
    }
    stage.db.close().await
}

/// `Diary` and `Minutes` are in other spaces, and the member can read both. What went to the trash there
/// must not come to a program that is for one space.
#[tokio::test]
async fn a_program_for_one_space_finds_only_that_in_the_trash() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    for page in [pages.diary, pages.shared, pages.restricted] {
        stage
            .post(&a.member, &path(page, "/trash"), Value::Null)
            .await?;
    }
    let team = pages.team.id;
    let secret = a.space_token(&stage.db, &a.member, TokenScope::Read, team);
    let uri = format!("/api/workspaces/{}/trash", a.id.0);
    let call = stage.app.call(Method::GET, &uri);
    let call = call.header(header::AUTHORIZATION, format!("Bearer {}", secret.await?));
    let listed: TrashPart = call.send().await?.json()?;
    let listed: Vec<PageId> = listed.items.iter().map(|page| page.id).collect();
    assert_eq!(listed, [pages.trashed]);
    let all: TrashPart = stage.get(&a.member, "/trash").await?.json()?;
    assert_eq!(all.items.len(), 4, "the member sees all of them");
    stage.db.close().await
}

/// A form puts the message next to the field that is named.
#[tokio::test]
async fn a_bad_part_of_a_change_to_a_page_is_named() -> Result<()> {
    let stage = Stage::new().await?;
    let one = path(stage.pages.child, "");
    for (field, edit) in [
        ("title", json!({ "title": "x".repeat(501) })),
        ("icon", json!({ "icon": "x" })),
        (
            "expected_titles",
            json!({ "title": "x", "expected_titles": vec!["x"; 21] }),
        ),
        ("expected_titles", json!({ "expected_titles": ["x"] })),
        ("title", json!({})),
        ("title", json!({ "title": null, "icon": null })),
        ("other_names", json!({ "other_names": vec!["x"; 11] })),
        // In the words of before, of which only a new title is still taken.
        ("edit", json!({ "edit": "clear_icon" })),
    ] {
        let refused = stage.send(&stage.world.a.owner, Method::PATCH, &one, edit);
        let refused = refused.await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some(field));
    }
    stage.db.close().await
}

/// All of a change is made, or nothing is. What it made another one is in the answer, and sent back it undoes it.
#[tokio::test]
async fn a_page_gets_a_title_an_icon_and_other_names_at_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, one) = (&stage.world.a.member, path(stage.pages.child, ""));
    let change = async |body: Value| stage.send(member, Method::PATCH, &one, body).await;
    let all = json!({ "title": "Money", "icon": "\u{1f4b0}", "other_names": ["Costs"], "expected_titles": ["Budget"] });
    let changed: ChangedPage = change(all.clone()).await?.json()?;
    let shown = |page: &ChangedPage| {
        let node = &page;
        json!({ "title": node.title, "icon": node.icon, "other_names": node.other_names })
    };
    let now = json!({ "title": "Money", "icon": "\u{1f4b0}", "other_names": ["Costs"] });
    assert_eq!(shown(&changed), now);
    let was = json!(changed.was);
    assert_eq!(
        was,
        json!({ "title": "Budget", "icon": "", "other_names": [], "expected_titles": ["Money"],
                "expected_icon": "\u{1f4b0}", "expected_other_names": ["Costs"] })
    );

    // The title is not the one that is expected, so the icon stays as well.
    let late = json!({ "title": "Cash", "icon": "", "expected_titles": ["Budget"] });
    let late = change(late).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::TitleChanged));
    // The same once more changes nothing, and there is nothing to undo.
    let again: ChangedPage = change(all).await?.json()?;
    assert_eq!((shown(&again), again.was), (now, None));

    // Somebody has added a name since: what was there before does not take it away.
    let more = json!({ "other_names": ["Costs", "Rent"] });
    change(more).await?.json::<ChangedPage>()?;
    let late = change(was.clone()).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::ValueChanged));
    change(json!({ "other_names": ["Costs"] }))
        .await?
        .json::<ChangedPage>()?;

    let undone: ChangedPage = change(was.clone()).await?.json()?;
    let before = json!({ "title": "Budget", "icon": null, "other_names": [] });
    assert_eq!(shown(&undone), before);
    stage.db.close().await
}

/// A tab that was open when the server was updated sends this when its writer goes on typing: no title is lost.
#[tokio::test]
async fn a_new_title_is_taken_in_the_words_of_before() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, one) = (&stage.world.a.member, path(stage.pages.child, ""));
    let set = async |title: &str, expected: Value| {
        let old = json!({ "edit": "set_title", "title": title, "expected": expected });
        stage.send(member, Method::PATCH, &one, old).await
    };
    let changed = set("Fish", json!(["Budget"])).await?;
    assert_eq!(changed.json::<Page>()?.title.as_str(), "Fish");
    let late = set("Fi", json!(["Budget"])).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::TitleChanged));
    let last = set("Carp", Value::Null).await?;
    assert_eq!(last.json::<Page>()?.title.as_str(), "Carp");
    stage.db.close().await
}

/// What a browser sends when somebody types on and closes the tab: both are on their way, in any order.
#[tokio::test]
async fn an_older_title_that_comes_late_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, one) = (&stage.world.a.member, path(stage.pages.child, ""));
    let set = |title: &str, expected: &[&str]| {
        let body = json!({ "title": title, "expected_titles": expected });
        stage.send(member, Method::PATCH, &one, body)
    };
    let newer = set("Fish", &["Budget", "Fi"]).await?;
    assert_eq!(newer.json::<Page>()?.title.as_str(), "Fish");
    let older = set("Fi", &["Budget"]).await?;
    assert_eq!(older.refused_as()?, (409, ApiErrorCode::TitleChanged));
    // The caller has to read the page, which asks what they may see now.
    let said = String::from_utf8(older.body.to_vec())?;
    assert!(!said.contains("Fish") && !said.contains("Budget"), "{said}");

    let mut there = "Fish".to_owned();
    for round in 0..10 {
        let (first, second) = (format!("Ca {round}"), format!("Carp {round}"));
        let known = [there.as_str(), first.as_str()];
        let older = set(&first, &known[..1]);
        let newer = set(&second, &known);
        let (older, newer) = if round % 2 == 0 {
            tokio::join!(older, newer)
        } else {
            let (newer, older) = tokio::join!(newer, older);
            (older, newer)
        };
        assert_eq!(newer?.status, StatusCode::OK, "round {round}");
        let status = older?.status;
        assert!(
            matches!(status, StatusCode::OK | StatusCode::CONFLICT),
            "{status}"
        );
        let page: Page = stage.get(member, &one).await?.json()?;
        assert_eq!(page.title.as_str(), second, "round {round}");
        there = second;
    }
    stage.db.close().await
}
