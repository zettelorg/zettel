//! The lines about tags, word for word.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{BlockColor, TokenScope};
use zettel_test_support::fixtures::{TagWorld, Tags};

use super::Assistant;
use super::lines::{Scene, line, say};
use crate::support::App;

#[tokio::test]
async fn what_happens_to_a_tag_is_said() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, pages) = (&scene.world.a, &scene.pages);
    let tags = TagWorld::create(&scene.db, a, pages).await?;
    let admin = scene.assistant(&a.admin).await?;
    let edit = |tag, edit| json!({ "tag_id": tag, "body": edit });
    let rename = json!({ "edit": "rename", "name": "Begin here" });
    let color = json!({ "edit": "set_color", "color": "rose" });
    let on = |page, tag| json!({ "page_id": page, "tag_id": tag });
    let expected = [
        (
            "create_tag",
            json!({ "name": "Soup", "color": "blue" }),
            "New tag. The name is seen by 4 people",
        ),
        (
            "change_tag",
            edit(tags.read_me, rename),
            "Rename a tag. The name is seen by 5 people, 1 of them a guest. Now: Read me",
        ),
        (
            "change_tag",
            edit(tags.internal, color),
            "Change the color of a tag. It is seen by 4 people: internal",
        ),
        (
            "delete_tag",
            json!({ "tag_id": tags.read_me }),
            "For good: a tag, which goes off 2 of the pages that you can see: Read me",
        ),
        (
            "delete_tag",
            json!({ "tag_id": tags.internal }),
            "For good: a tag, which goes off 2 of the pages that you can see, 1 of them in the trash: internal",
        ),
        (
            "delete_tag",
            json!({ "tag_id": tags.personnel }),
            "For good: a tag, which goes off 0 of the pages that you can see, and some that you cannot see: Personnel",
        ),
        (
            "tag_page",
            on(pages.extended, tags.internal),
            "Put a tag on a page. Read by 5 people, 1 of them a guest: internal → General / Plan / Notes for Gus",
        ),
        (
            "untag_page",
            on(pages.child, tags.internal),
            "Take a tag off a page. Read by 4 people: internal → General / Plan / Budget",
        ),
        (
            "change_page",
            json!({ "page_id": pages.child, "body": { "edit": "set_other_names", "names": ["Costs"] } }),
            "Read by 4 people: General / Plan / Budget",
        ),
    ];
    say(&admin, &expected).await?;

    // Nobody sees the difference between these two, so the line says it.
    let more = Tags::new(&scene.db, a).await?;
    let mut twins = Vec::new();
    for name in ["Soup", "Soup\u{200b}"] {
        let tag = more.tag(name, BlockColor::Blue, &[pages.root]).await?;
        twins.push(line(&admin, "delete_tag", json!({ "tag_id": tag })).await?);
    }
    let first = "For good: a tag, which goes off 1 of the pages that you can see: Soup";
    assert_eq!(twins[0], first, "there was no other one yet");
    let (_, mark) = twins[1].split_once('‹').context("no mark")?;
    ensure!(mark.starts_with("2 of 2 with this name"), "{twins:?}");

    // A program for one space hears of nothing outside of it.
    let secret = a
        .space_token(&scene.db, &a.member, TokenScope::Write, pages.team.id)
        .await?;
    let confined = Assistant::new(&App::new(&scene.db), secret);
    let hidden = confined
        .call("tag_page", on(pages.root, tags.personnel))
        .await?;
    assert_eq!(hidden.code(), "not_found");
    let expected = [(
        "tag_page",
        on(pages.root, tags.internal),
        "Put a tag on a page. Read by 4 people: internal → General / Plan",
    )];
    say(&confined, &expected).await?;
    scene.db.close().await
}
