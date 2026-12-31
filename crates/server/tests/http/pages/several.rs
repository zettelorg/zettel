//! Several pages in one request, as a client sees it. What each may do is tested with the database, in
//! `crates/db/tests/db/tree/several.rs` and `tags/several.rs`.

use anyhow::{Context as _, Result};
use axum::http::StatusCode;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, CreatedPage, MovedPages, PageId, SeveralPages, TaggedPages, TrashedPages,
};
use zettel_test_support::fixtures::TagWorld;

use super::Stage;

/// An answer says where each page was, in the words of a request that puts it back.
#[tokio::test]
async fn pages_are_moved_tagged_trashed_and_restored_together() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, member) = (&stage.pages, &stage.world.a.member);
    let made = json!({ "space_id": pages.team.id, "title": "List", "tags": ["Garden"] });
    let made = stage.post(member, "/pages", made).await?;
    let made: CreatedPage = made.json()?;
    let tags = made.tags.unwrap_or_default();
    assert_eq!(tags.len(), 1);
    let both = json!([made.id, pages.child]);

    let to = json!({ "page_ids": both, "parent_page_id": pages.extended, "access_change": "ask" });
    let asked = stage.post(member, "/pages/move", to).await?;
    assert_eq!(asked.refused_as()?, (403, ApiErrorCode::Forbidden));
    let to = json!({ "page_ids": both, "space_id": pages.team.id, "position": "first" });
    let moved = stage.post(member, "/pages/move", to).await?;
    let told: Value = moved.json()?;
    // The new place is there once, and each old one as the request that puts pages back there.
    let [now] = told["now"].as_array().context("no places")?.as_slice() else {
        anyhow::bail!("not one place: {told}");
    };
    assert_eq!(now["space_id"], json!(pages.team.id));
    assert_eq!(now["in_space_id"], json!(pages.team.id));
    assert_eq!(now["pages"].as_array().map(Vec::len), Some(2));
    let was = told["was"].as_array().context("nothing was before")?;
    let first =
        json!({ "page_ids": [pages.child], "parent_page_id": pages.root, "position": "first" });
    assert!(was.len() == 2 && was.contains(&first), "{told}");
    for was in was {
        let back = stage.post(member, "/pages/move", was.clone()).await?;
        assert_eq!(back.status, StatusCode::OK);
    }
    let back = stage.post(member, "/pages/move", first).await?;
    let back: MovedPages = back.json()?;
    let [now] = back.now.as_slice() else {
        anyhow::bail!("not one place: {back:?}");
    };
    assert_eq!(now.parent_page_id, Some(pages.root));
    // The space has a name of its own there, so what is said of the place is one that a move takes.
    assert_eq!((now.space_id, now.in_space_id), (None, Some(pages.team.id)));
    let place = json!({ "page_ids": [pages.child], "parent_page_id": now.parent_page_id, "space_id": now.space_id });
    let again = stage.post(member, "/pages/move", place).await?;
    assert_eq!(again.json::<MovedPages>()?.now, back.now);

    let tags = json!({ "page_ids": both, "add": ["garden", "Soup"] });
    let tagged = stage.post(member, "/pages/tags", tags).await?;
    let tagged: TaggedPages = tagged.json()?;
    for page in &tagged.pages {
        let names: Vec<_> = page.tags.iter().map(|tag| tag.as_str()).collect();
        assert_eq!(names, ["Garden", "Soup"]);
    }

    let trash = json!({ "page_ids": both });
    let trashed = stage.post(member, "/trash", trash.clone()).await?;
    let trashed: TrashedPages = trashed.json()?;
    let lines: Vec<_> = trashed.pages.iter().map(|page| page.id).collect();
    assert_eq!((json!(lines), trashed.went_along), (both.clone(), vec![]));
    let restored = stage.post(member, "/pages/restore", trash).await?;
    let restored: MovedPages = restored.json()?;
    assert_eq!((restored.now.len(), restored.was.len()), (2, 0));
    stage.db.close().await
}

/// Whoever sent a hundred ids has to know which one it is.
#[tokio::test]
async fn a_refusal_says_which_of_them_it_is_about() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, member) = (&stage.pages, &stage.world.a.member);
    TagWorld::create(&stage.db, &stage.world.a, pages).await?;
    let top = pages.team.id;
    let missing = PageId::generate();
    let move_two = |page: PageId| json!({ "page_ids": [pages.child, page], "space_id": top });
    let tag = |page: PageId| json!({ "page_ids": [pages.child, page], "add": ["Soup"] });
    let two = |page: PageId| json!({ "page_ids": [page, pages.child] });
    let not_found = (404, ApiErrorCode::NotFound);
    let trashed = (409, ApiErrorCode::PageTrashed);
    let conflict = (409, ApiErrorCode::Conflict);
    for (at, body, page, code) in [
        ("/pages/move", move_two(missing), missing, not_found),
        (
            "/pages/move",
            move_two(pages.trashed),
            pages.trashed,
            trashed,
        ),
        (
            "/pages/tags",
            tag(pages.orphaned),
            pages.orphaned,
            not_found,
        ),
        ("/trash", two(pages.trashed), pages.trashed, trashed),
        ("/pages/restore", two(pages.trashed), pages.child, conflict),
    ] {
        let refused = stage.post(member, at, body).await?;
        assert_eq!(refused.refused_as()?, code, "{at}");
        let error = refused.error()?;
        assert_eq!(error.field.as_deref(), Some("page_ids"));
        assert!(error.message.contains(&page.0.to_string()), "{error:?}");
    }
    // Another reason does not take another request.
    let mixed = json!({ "page_ids": [pages.trashed, pages.child, missing], "space_id": top });
    let refused = stage.post(member, "/pages/move", mixed).await?;
    assert_eq!(refused.refused_as()?, trashed);
    let said = refused.error()?.message;
    for (page, is_named) in [(pages.trashed, true), (missing, true), (pages.child, false)] {
        assert_eq!(said.contains(&page.0.to_string()), is_named, "{said}");
    }
    // The place has a field of its own, and no page is wrong.
    let nowhere = json!({ "page_ids": [pages.child], "parent_page_id": missing });
    let refused = stage.post(member, "/pages/move", nowhere).await?;
    assert_eq!(refused.refused_as()?, not_found);
    let refused = refused.error()?;
    assert_eq!(refused.field.as_deref(), Some("parent_page_id"));
    assert!(refused.message.contains("the place"), "{refused:?}");
    let both = json!({ "page_ids": [pages.child], "add": ["Read me"], "remove": ["READ me"] });
    let refused = stage.post(member, "/pages/tags", both).await?.error()?;
    assert_eq!(refused.field.as_deref(), Some("remove"));
    assert!(refused.message.contains("Read me"), "{refused:?}");
    let too_many = vec![missing; SeveralPages::MAX + 1];
    for (at, body, field) in [
        (
            "/pages/move",
            json!({ "page_ids": [missing] }),
            "parent_page_id",
        ),
        ("/pages/tags", json!({ "page_ids": [missing] }), "add"),
        ("/trash", json!({ "page_ids": [] }), "page_ids"),
        (
            "/pages/restore",
            json!({ "page_ids": too_many }),
            "page_ids",
        ),
        (
            "/pages/move",
            json!({ "page_ids": [missing], "after_page_id": missing }),
            "after_page_id",
        ),
    ] {
        let refused = stage.post(member, at, body).await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some(field), "{at}");
    }
    stage.db.close().await
}
