//! Whom a line counts: people who gain or lose something by a change, wherever it reaches them.

use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_api::{AccessLevel, Grantee, PageId, TokenScope, WorkspaceRole};
use zettel_test_support::fixtures::{Actor, Tree};

use super::lines::{Scene, in_page, in_space, in_the, line, say};
use super::{Assistant, Told};

/// Whoever was invited to a page below has no part in the one above, and loses theirs all the same.
#[tokio::test]
async fn the_readers_of_every_page_that_goes_along_are_said() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let tree = Tree::new(&scene.db, a);
    let invite = async |parent: PageId, name: &str| {
        let guest = a.person(&scene.db, name, WorkspaceRole::Guest).await?;
        let page = tree.page(in_the(parent), name).await?;
        let list = tree.extend(page).await?;
        let user_id = guest.id;
        tree.grant(list, Grantee::User { user_id }, AccessLevel::View)
            .await?;
        anyhow::Ok(page)
    };
    let owner = scene.assistant(&a.owner).await?;
    let root = json!({ "page_id": pages.root });
    let order = json!({ "to": "last" });
    let to = in_space(pages.empty.id);
    let away = json!({ "page_id": pages.root, "parent": to, "order": order });
    // The guest reads `Notes for Gus`, and the member alone reads `Salaries`.
    let expected = [
        (
            "trash_page",
            root.clone(),
            "To the trash, and 2 below, and some below that you cannot see. \
             Read by 5 people, 1 of them a guest. Page: General / Plan",
        ),
        (
            "move_page_changing_access",
            away,
            "Move, and 2 below, and some below that you cannot see. Readers: 4 → 1. \
             3 people can do less: 3 no access. 2 people, 1 of them a guest, read only something below it. \
             Page: General / Plan → Garden",
        ),
    ];
    say(&owner, &expected).await?;

    // One below is kept, so whoever reads only that loses nothing.
    let inside = invite(pages.root, "Gone").await?;
    let kept = tree.page(in_the(inside), "Kept").await?;
    let list = tree.restrict(kept).await?;
    for actor in [&a.admin, &a.member] {
        let grantee = Grantee::User { user_id: actor.id };
        tree.grant(list, grantee, AccessLevel::Full).await?;
    }
    let visitor = a.person(&scene.db, "Visitor", WorkspaceRole::Guest).await?;
    let grantee = Grantee::User {
        user_id: visitor.id,
    };
    tree.grant(list, grantee, AccessLevel::View).await?;
    tree.trash(inside).await?;
    let delete = json!({ "page_id": inside });
    let says = "For good; some that you cannot fully access are kept. Read by 5 people, 1 of them a guest. \
                Page: General / Plan / Gone";
    say(&owner, &[("delete_page", delete, says)]).await?;
    scene.db.close().await
}

/// While somebody was a guest, others could get into their private space. A member has it alone.
#[tokio::test]
async fn whoever_has_to_leave_a_private_space_is_said() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let tree = Tree::new(&scene.db, a);
    let guest = "UPDATE memberships SET role = 'guest' WHERE user_id = $1::uuid";
    scene.db.run(guest, &[&a.member.id.0.to_string()]).await?;
    let share = async |with: &Actor| {
        let grantee = Grantee::User { user_id: with.id };
        tree.grant(pages.private.list, grantee, AccessLevel::Full)
            .await
    };
    let promote = json!({ "user_id": a.member.id, "role": "member" });
    let (owner, admin) = (
        scene.assistant(&a.owner).await?,
        scene.assistant(&a.admin).await?,
    );
    let is_member = "member-a (guest, member-a@example.org) will be a member. Of the pages that you can see, \
                     they open 3 more";
    share(&a.admin).await?;
    let others = format!(
        "{is_member}. Their private space is theirs alone again: 1 person has no access to it any more"
    );
    let own = format!(
        "{is_member}, and can do more with 1 that they can open now. Their private space is theirs alone \
         again: you have no access to it any more"
    );
    say(&owner, &[("change_member_role", promote.clone(), &others)]).await?;
    say(&admin, &[("change_member_role", promote.clone(), &own)]).await?;
    share(&a.guest).await?;
    let two = "2 people, 1 of them a guest, and you are one of them, have no access to it any more";
    let said = line(&admin, "change_member_role", promote.clone()).await?;
    assert!(said.ends_with(two), "{said}");
    admin.insist("change_member_role", promote).await?.done()?;
    let left = "SELECT user_id::text FROM access_grants WHERE access_list_id = $1::uuid";
    let left = scene
        .db
        .texts(left, &[&pages.private.list.0.to_string()])
        .await?;
    assert_eq!(left, [Some(a.member.id.0.to_string())]);
    scene.db.close().await
}

/// Then the pages that they see change with it, and none of these may be left out.
#[tokio::test]
async fn somebody_who_goes_into_a_group_themselves_reads_what_that_opens() -> Result<()> {
    let scene = Scene::new().await?;
    let (pages, a) = (&scene.pages, &scene.world.a);
    let tree = Tree::new(&scene.db, a);
    let group = Grantee::Group { group_id: a.group };
    tree.grant(pages.closed.list, group, AccessLevel::View)
        .await?;
    let owner = scene.assistant(&a.owner).await?;
    let join = json!({ "group_id": a.group, "user_id": a.owner.id });
    let said = line(&owner, "add_group_member", join).await?;
    assert!(said.contains("they open 1 more"), "{said}");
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
