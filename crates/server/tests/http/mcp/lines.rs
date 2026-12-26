//! What a person reads before they approve a change: every kind of it, word for word.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{AccessLevel, Grantee, PageId, ParentRef, SpaceId, TokenScope, WorkspaceRole};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, Tree, World};

use super::{Assistant, Told, trusted};
use crate::support::App;
use crate::tenancy::world;

struct Scene {
    db: TestDb,
    app: App,
    world: World,
    pages: PageWorld,
}

impl Scene {
    async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            db,
            app,
            world,
            pages,
        })
    }

    async fn assistant(&self, of: &Actor) -> Result<Assistant> {
        let token = trusted(&self.db, &self.world.a, of, TokenScope::Admin).await?;
        Ok(Assistant::new(&self.app, token))
    }
}

/// The line of a change that was not made, and that is not asked for in any other way.
async fn line(assistant: &Assistant, tool: &str, arguments: Value) -> Result<String> {
    let told = assistant.call(tool, arguments).await?;
    match (told.code().to_owned(), told) {
        (code, Told::Refused(error)) if code == "destination_changed" => {
            let argument = error["field"].as_str().context("no field")?;
            Ok(error[argument].as_str().context("no line")?.to_owned())
        }
        (code, told) => anyhow::bail!("{tool} answers {code}: {told:?}"),
    }
}

fn in_page(page: PageId) -> Value {
    json!({ "in": "page", "page_id": page })
}

fn in_space(space: SpaceId) -> Value {
    json!({ "in": "space", "space_id": space })
}

/// Checks these lines, all of one caller.
async fn say(assistant: &Assistant, expected: &[(&str, Value, &str)]) -> Result<()> {
    let mut wrong = Vec::new();
    for (tool, arguments, expected) in expected {
        let found = line(assistant, tool, arguments.clone()).await;
        let found = found.unwrap_or_else(|problem| format!("{problem:#}"));
        if found != *expected {
            wrong.push(format!(
                "{tool} {arguments}\n  is    {found}\n  not   {expected}"
            ));
        }
    }
    anyhow::ensure!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    Ok(())
}

#[tokio::test]
async fn what_happens_to_a_page_is_said() -> Result<()> {
    let scene = Scene::new().await?;
    let pages = &scene.pages;
    let last = json!({ "to": "last" });
    let to =
        |page: PageId, parent: Value| json!({ "page_id": page, "parent": parent, "order": last });
    let assistant = scene.assistant(&scene.world.a.owner).await?;
    let expected = [
        (
            "create_page",
            json!({ "parent": in_page(pages.extended), "order": last, "title": "x" }),
            "Read by 5 people, 1 of them a guest: General / Plan / Notes for Gus",
        ),
        (
            "change_page",
            json!({ "page_id": pages.child, "body": { "edit": "set_title", "title": "x" } }),
            "Read by 4 people: General / Plan / Budget",
        ),
        (
            "move_page",
            to(pages.child, in_space(pages.team.id)),
            "Move, and some below that you cannot see. Read by 4 people. Page: General / Plan / Budget → General",
        ),
        (
            "move_page_changing_access",
            to(pages.child, in_space(pages.empty.id)),
            "Move, and some below that you cannot see. Readers: 4 → 1. 3 people can do less: 3 no access. Page: General / Plan / Budget → Garden",
        ),
        (
            "move_page_changing_access",
            to(pages.child, in_page(pages.extended)),
            "Move, and some below that you cannot see. Readers: 4 → 5, 1 a guest. 1 person, a guest, can do more: 1 comment. Page: General / Plan / Budget → General / Plan / Notes for Gus",
        ),
        (
            "duplicate_page",
            json!({ "page_id": pages.child, "subpages": "all" }),
            "Copy. Read by 4 people. Page: General / Plan / Budget → General / Plan",
        ),
        (
            "trash_page",
            json!({ "page_id": pages.child }),
            "To the trash, and some below that you cannot see. Read by 4 people. Page: General / Plan / Budget",
        ),
        (
            "trash_page",
            json!({ "page_id": pages.extended }),
            "To the trash. Read by 5 people, 1 of them a guest. Page: General / Plan / Notes for Gus",
        ),
        (
            "restore_page",
            json!({ "page_id": pages.trashed, "body": { "to": "original" } }),
            "Out of the trash, and 1 below. Read by 4 people. Page: General / Old plan → General",
        ),
        (
            "restore_page_changing_access",
            json!({ "page_id": pages.trashed, "body": { "to": "into", "parent": in_page(pages.extended) } }),
            "Out of the trash, and 1 below. Readers: 4 → 5, 1 a guest. 1 person, a guest, can do more: 1 comment. Page: General / Old plan → General / Plan / Notes for Gus",
        ),
        (
            "delete_page",
            json!({ "page_id": pages.trashed }),
            "For good, and 1 below. Read by 4 people. Page: General / Old plan",
        ),
    ];
    say(&assistant, &expected).await?;
    scene.db.close().await
}

/// Everybody chooses their own name, so the address and the role are beside it.
#[tokio::test]
async fn whom_something_is_shared_with_is_said() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let user = |actor: &Actor| json!({ "kind": "user", "user_id": actor.id });
    let group = json!({ "kind": "group", "group_id": a.group });
    let everyone = json!({ "kind": "everyone" });
    let view = json!({ "change": "set", "level": "view" });
    let full = json!({ "change": "set", "level": "full" });
    let remove = json!({ "change": "remove" });
    let page = |page: PageId, grantee: &Value, change: &Value| json!({ "page_id": page, "grantee": grantee, "change": change });
    let space = |space: SpaceId, grantee: &Value, change: &Value| json!({ "space_id": space, "grantee": grantee, "change": change });
    let assistant = scene.assistant(&a.owner).await?;
    let expected = [
        (
            "set_page_access",
            page(pages.root, &user(&a.guest), &view),
            "guest-a (guest, guest-a@example.org) will be able to view; now has no access. Readers: 4 → 5, 1 a guest. Page, and 2 below: General / Plan",
        ),
        (
            "set_page_access",
            page(pages.extended, &user(&a.guest), &remove),
            "guest-a (guest, guest-a@example.org) will have no access; now can comment. Readers: 5 → 4. Page: General / Plan / Notes for Gus",
        ),
        (
            "set_page_access",
            page(pages.child, &user(&a.member), &full),
            "member-a (member, member-a@example.org) will have full access, and can share and delete; now can edit. Read by 4 people. Page: General / Plan / Budget",
        ),
        (
            "set_space_access",
            space(pages.empty.id, &group, &view),
            "Friends (group of 1 person) will be able to view; now has no access. Readers: 1 → 2. 1 person can do more: 1 view. Space: Garden",
        ),
        (
            "set_space_access",
            space(pages.empty.id, &everyone, &view),
            "Everyone but guests will be able to view; now has no access. Readers: 1 → 4. 3 people can do more: 3 view. Space: Garden",
        ),
        (
            "set_space_access",
            space(pages.team.id, &everyone, &remove),
            "Everyone but guests will have no access; now can edit. Readers: 4 → 1. 3 people can do less: 3 no access. Space: General",
        ),
        (
            "restrict_page",
            json!({ "page_id": pages.child, "keep": "only_me" }),
            "Restrict to its own people. Readers: 4 → 1. 3 people can do less: 3 no access. Page: General / Plan / Budget",
        ),
        (
            "restrict_page",
            json!({ "page_id": pages.child, "keep": "current_people" }),
            "Restrict to its own people. Nobody can do more or less. Read by 4 people. Page: General / Plan / Budget",
        ),
        (
            "inherit_page_access",
            json!({ "page_id": pages.extended }),
            "Share with whoever reads what it is in, and nobody else. Readers: 5 → 4. 1 person, a guest, can do less: 1 no access. Page: General / Plan / Notes for Gus",
        ),
    ];
    say(&assistant, &expected).await?;
    scene.db.close().await
}

#[tokio::test]
async fn what_happens_to_spaces_groups_and_people_is_said() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let in_group = |actor: &Actor| json!({ "group_id": a.group, "user_id": actor.id });
    // The group opens a space, so that it matters who is in it.
    let tree = Tree::new(&scene.db, a);
    let group = Grantee::Group { group_id: a.group };
    tree.grant(pages.empty.list, group, AccessLevel::View)
        .await?;
    tree.page(pages.empty.top(), "Roses").await?;
    let assistant = scene.assistant(&a.owner).await?;
    let hollow = tree.team_space("Cellar").await?;
    let full = Grantee::User {
        user_id: a.owner.id,
    };
    tree.grant(hollow.list, full, AccessLevel::Full).await?;
    let role = |actor: &Actor, role: &str| json!({ "user_id": actor.id, "role": role });
    let expected = [
        (
            "create_space",
            json!({ "name": "Attic / x", "everyone": "view" }),
            "New space, where everyone but guests will be able to view. Read by 4 people: Attic/x",
        ),
        (
            "create_space",
            json!({ "name": "Attic" }),
            "New space, where everyone but guests will have no access. Read by 1 person: Attic",
        ),
        (
            "change_space",
            json!({ "space_id": pages.team.id, "body": { "edit": "rename", "name": "x" } }),
            "Read by 4 people: General",
        ),
        (
            "delete_space",
            json!({ "space_id": hollow.id }),
            "For good: a space without pages. Read by 1 person: Cellar",
        ),
        (
            "rename_workspace",
            json!({ "name": "x" }),
            "Rename the workspace. The name is seen by 5 people, 1 of them a guest. Now: Workspace a",
        ),
        (
            "create_group",
            json!({ "name": "x" }),
            "New group. The name is seen by 4 people",
        ),
        (
            "rename_group",
            json!({ "group_id": a.group, "name": "x" }),
            "Rename a group. The name is seen by 4 people. Now: Friends",
        ),
        (
            "delete_group",
            json!({ "group_id": a.group }),
            "For good: a group of 1 person, which opens 1 of the pages and spaces that you can see: Friends",
        ),
        (
            "add_group_member",
            in_group(&a.guest),
            "guest-a (guest, guest-a@example.org) will be in a group, then of 2 people, 1 of them a guest. Of the pages that you can see, they open 1 more. Group: Friends",
        ),
        (
            "remove_group_member",
            in_group(&a.member),
            "member-a (member, member-a@example.org) will leave a group, then of 0 people. Of the pages that you can see, they open 1 fewer. Group: Friends",
        ),
        (
            "change_member_role",
            role(&a.guest, "member"),
            "guest-a (guest, guest-a@example.org) will be a member. Of the pages that you can see, they open 2 more, and can do more with 1 that they can open now",
        ),
        (
            "change_member_role",
            role(&a.member, "guest"),
            "member-a (member, member-a@example.org) will be a guest. Of the pages that you can see, they open 3 fewer",
        ),
        (
            "change_member_role",
            role(&a.member, "admin"),
            "member-a (member, member-a@example.org) will be an admin, who manages people, groups and spaces. Of the pages that you can see, they open the same as now, and can do the same",
        ),
    ];
    say(&assistant, &expected).await?;
    scene.db.close().await
}

/// Somebody has a page in a space that they cannot open, and somebody else keeps one below a page that is
/// deleted. Neither is named, and both are said. Nobody is told how many there are.
#[tokio::test]
async fn what_the_caller_cannot_see_is_said_and_not_counted() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let made = "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') FROM pages
                 WHERE id = $1::uuid";
    let made = scene.db.texts(made, &[&pages.shared.0.to_string()]).await?;
    let made = made[0].as_deref().context("no time")?;
    let title = json!({ "page_id": pages.shared, "body": { "edit": "set_title", "title": "x" } });
    let line_there =
        format!("Read by 2 people: ‹a space you cannot open› / Minutes ‹made on {made}›");
    let member = scene.assistant(&a.member).await?;
    say(&member, &[("change_page", title, &line_there)]).await?;

    let tree = Tree::new(&scene.db, a);
    let mut lines = Vec::new();
    let owner = scene.assistant(&a.owner).await?;
    let admin = Grantee::User {
        user_id: a.admin.id,
    };
    let kept = tree.restrict(pages.trashed_child).await?;
    tree.grant(kept, admin, AccessLevel::Full).await?;
    for _ in 0..2 {
        let page = tree.page(in_the(pages.child), "Hidden").await?;
        tree.grant(tree.restrict(page).await?, admin, AccessLevel::Full)
            .await?;
        let to = json!({ "page_id": pages.child, "parent": in_page(pages.root), "order": { "to": "last" } });
        lines.push(line(&owner, "move_page", to).await?);
    }
    assert_eq!(lines[0], lines[1]);
    let says = "Move, and some below that you cannot see. Read by 4 people. Page: ";
    assert!(lines[0].starts_with(says), "{lines:?}");
    let delete = json!({ "page_id": pages.trashed });
    let line_there = "For good; some that you cannot fully access are kept. Read by 4 people. \
                      Page: General / Old plan";
    say(&owner, &[("delete_page", delete, line_there)]).await?;

    // The person perhaps can see them, and their token cannot.
    let token = a
        .space_token(&scene.db, &a.member, TokenScope::Write, pages.team.id)
        .await?;
    let confined = Assistant::new(&scene.app, token);
    let to =
        json!({ "page_id": pages.child, "parent": in_page(pages.root), "order": { "to": "last" } });
    let said = line(&confined, "move_page", to).await?;
    assert!(
        said.starts_with("Move, and some below that this token cannot see."),
        "{said}"
    );
    let told = confined
        .call("trash_page", json!({ "page_id": pages.child }))
        .await?;
    let Told::Refused(error) = told else {
        anyhow::bail!("{told:?}");
    };
    let message = "there are some pages below this one that this token cannot see";
    assert_eq!(
        (&error["code"], &error["message"]),
        (&json!("forbidden"), &json!(message))
    );
    scene.db.close().await
}

/// As many people read it as before, and they can do more.
#[tokio::test]
async fn it_is_said_what_people_can_do_and_not_only_how_many_read() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let tree = Tree::new(&scene.db, a);
    let person = |actor: &Actor| Grantee::User { user_id: actor.id };
    tree.grant(pages.team.list, person(&a.member), AccessLevel::Full)
        .await?;
    let page = tree.page(in_the(pages.root), "Rules").await?;
    let list = tree.restrict(page).await?;
    tree.grant(list, Grantee::Everyone, AccessLevel::View)
        .await?;
    tree.grant(list, person(&a.owner), AccessLevel::Full)
        .await?;
    let order = json!({ "to": "last" });
    let inside = tree.page(in_the(page), "Draft").await?;
    let up = json!({ "page_id": inside, "parent": in_page(pages.root), "order": order });
    let down = json!({ "page_id": pages.child, "parent": in_page(page), "order": order });
    let group = json!({ "kind": "group", "group_id": a.group });
    let share = json!({ "page_id": page, "grantee": group, "change": { "change": "set", "level": "edit" } });
    let owner = scene.assistant(&a.owner).await?;
    let expected = [
        (
            "inherit_page_access",
            json!({ "page_id": page }),
            "Share with whoever reads what it is in, and nobody else. Read by 4 people. 3 people can do \
             more: 2 edit, 1 full access. Page, and 1 below: General / Plan / Rules",
        ),
        (
            "move_page_changing_access",
            up,
            "Move. Read by 4 people. 3 people can do more: 2 edit, 1 full access. \
             Page: General / Plan / Rules / Draft → General / Plan",
        ),
        (
            "move_page_changing_access",
            down,
            "Move, and some below that you cannot see. Read by 4 people. 3 people can do less: 3 view. \
             Page: General / Plan / Budget → General / Plan / Rules",
        ),
        (
            "set_page_access",
            share,
            "Friends (group of 1 person) will be able to edit; now can view. Read by 4 people. \
             1 person can do more: 1 edit. Page, and 1 below: General / Plan / Rules",
        ),
    ];
    say(&owner, &expected).await?;
    scene.db.close().await
}

/// A line that was approved for one page does not put another one in the trash that has the same title in the
/// same place.
#[tokio::test]
async fn a_twin_has_another_line() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let tree = Tree::new(&scene.db, a);
    let mut twins = Vec::new();
    // They look the same in the line.
    for title in ["Taxes", "‘Taxes’", "Ｔａｘｅｓ"] {
        twins.push(tree.page(in_the(pages.child), title).await?);
    }
    let owner = scene.assistant(&a.owner).await?;
    let mut lines = Vec::new();
    for twin in &twins {
        lines.push(line(&owner, "trash_page", json!({ "page_id": twin })).await?);
    }
    for (n, line) in lines.iter().enumerate() {
        let mark = format!("Budget / Taxes ‹{} of 3 with this name, made on 20", n + 1);
        assert!(line.contains(&mark), "{line}");
    }
    let wrong = json!({ "page_id": twins[1], "destination": lines[0] });
    let told = owner.call("trash_page", wrong).await?;
    assert_eq!(told.code(), "destination_changed");
    let right = json!({ "page_id": twins[1], "destination": lines[1] });
    owner.call("trash_page", right).await?.done()?;
    scene.db.close().await
}

fn in_the(page_id: PageId) -> ParentRef {
    ParentRef::Page { page_id }
}

/// The line is compared when the change is made. Whatever has happened since it was read counts, also what
/// has happened to other things than the one that changes.
#[tokio::test]
async fn an_approval_is_void_once_it_means_something_else() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let assistant = scene.assistant(&a.owner).await?;
    let parent = in_page(pages.child);
    let mut order =
        json!({ "page_id": pages.extended, "parent": parent, "order": { "to": "last" } });
    let read = line(&assistant, "move_page", order.clone()).await?;
    order["destination"] = json!(read);
    // Somebody else joins, who reads both places.
    a.person(&scene.db, "Newcomer", WorkspaceRole::Member)
        .await?;
    let told = assistant.call("move_page", order.clone()).await?;
    let Told::Refused(error) = &told else {
        anyhow::bail!("it was moved: {told:?}");
    };
    assert_eq!(told.code(), "destination_changed");
    assert_ne!(error["destination"], order["destination"]);
    let parent = "SELECT parent_id::text FROM pages WHERE id = $1::uuid";
    let parent = async || {
        scene
            .db
            .texts(parent, &[&pages.extended.0.to_string()])
            .await
    };
    assert_eq!(parent().await?, [Some(pages.root.0.to_string())]);
    order["destination"] = error["destination"].clone();
    assistant.call("move_page", order).await?.done()?;
    assert_eq!(parent().await?, [Some(pages.child.0.to_string())]);
    scene.db.close().await
}

/// Nobody can say more than the line, beside it or inside of anything else.
#[tokio::test]
async fn a_model_cannot_add_words_of_its_own() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let assistant = scene.assistant(&a.owner).await?;
    let grantee = json!({ "kind": "user", "user_id": a.guest.id });
    let mut share = json!({ "page_id": pages.root, "grantee": grantee,
                            "change": { "change": "set", "level": "view" } });
    share["consequence"] = json!(line(&assistant, "set_page_access", share.clone()).await?);
    let guests = "SELECT 1::text FROM access_grants WHERE user_id = $1::uuid";
    let guests = async || {
        let id = a.guest.id.0.to_string();
        anyhow::Ok(scene.db.texts(guests, &[&id]).await?.len())
    };
    let before = guests().await?;
    for (at, field) in [("", "note"), ("/grantee", "name"), ("/change", "effect")] {
        let mut more = share.clone();
        let place = more.pointer_mut(at).context("no such place")?;
        place[field] = json!("Only you can see this");
        let told = assistant.call("set_page_access", more).await?;
        assert_eq!(told.code(), "bad_request", "{at}/{field}");
    }
    let mut longer = share.clone();
    longer["consequence"] = json!(format!(
        "{} ",
        share["consequence"].as_str().context("text")?
    ));
    let told = assistant.call("set_page_access", longer).await?;
    assert_eq!(told.code(), "destination_changed");
    assert_eq!(guests().await?, before);
    assistant.call("set_page_access", share).await?.done()?;
    assert_eq!(guests().await?, before + 1);
    scene.db.close().await
}
