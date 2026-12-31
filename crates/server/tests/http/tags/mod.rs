//! Tags over HTTP: what is refused, and how. Who may do what is in the sweep, and what everybody sees in `leaks`.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, Page, Tag, TagId, TagList, TagsOfPage};
use zettel_test_support::fixtures::{PageWorld, TagWorld};

use crate::tenancy::{send, uri, world};

#[tokio::test]
async fn a_name_that_is_taken_is_named() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let tags = TagWorld::create(&db, a, &pages).await?;
    let of = |tag: TagId| uri(a, &format!("/tags/{}", tag.0));
    let blue = json!({ "name": "READ ME", "color": "blue" });
    let rename = json!({ "name": "read me" });
    for (method, at, body) in [
        (Method::POST, uri(a, "/tags"), blue),
        (Method::PATCH, of(tags.internal), rename.clone()),
    ] {
        let taken = send(&app, &a.member, method, &at, body).await?;
        assert_eq!(taken.refused_as()?, (409, ApiErrorCode::Conflict));
        assert_eq!(taken.error()?.field.as_deref(), Some("name"));
    }
    let own = send(&app, &a.member, Method::PATCH, &of(tags.read_me), rename).await?;
    assert_eq!(own.json::<Tag>()?.name.as_str(), "read me");

    for (body, field) in [
        (json!({ "name": " ", "color": "blue" }), "name"),
        (json!({ "name": "x".repeat(101), "color": "blue" }), "name"),
        (json!({ "name": "x", "color": "pink" }), "color"),
        (json!({ "color": "blue" }), "name"),
    ] {
        let wrong = send(&app, &a.member, Method::POST, &uri(a, "/tags"), body).await?;
        assert_eq!(wrong.refused_as()?, (400, ApiErrorCode::BadRequest));
        let error = wrong.error()?;
        let named = error.field.as_deref() == Some(field) || error.message.contains(field);
        assert!(named, "{field}: {error:?}");
    }
    db.close().await
}

/// The colour goes by the name then, so the same tag looks the same wherever it is made.
#[tokio::test]
async fn a_tag_needs_only_a_name_and_is_found_by_a_part_of_it() -> Result<()> {
    let (db, people, app) = world().await?;
    let mut made = Vec::new();
    for (workspace, name) in [(&people.a, "Cr\u{e8}me"), (&people.b, "CR\u{c8}ME")] {
        let at = uri(workspace, "/tags");
        let who = &workspace.member;
        let answer = send(&app, who, Method::POST, &at, json!({ "name": name })).await?;
        assert_eq!(answer.status, StatusCode::CREATED);
        made.push(answer.json::<Tag>()?);
        for (part, count) in [("?name=OM", 0), ("?name=cre", 1), ("?name=", 1), ("", 1)] {
            let at = format!("{at}{part}");
            let found = send(&app, who, Method::GET, &at, Value::Null).await?;
            let found = found.json::<TagList>()?.items;
            assert_eq!(found.len(), count, "{part}");
        }
    }
    assert_eq!(made[0].color, made[1].color);
    db.close().await
}

/// Whoever got no answer asks again.
#[tokio::test]
async fn doing_it_twice_is_as_good_as_once() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let tags = TagWorld::create(&db, a, &pages).await?;
    let on = uri(
        a,
        &format!("/pages/{}/tags/{}", pages.root.0, tags.unused.0),
    );
    let of = uri(a, &format!("/tags/{}", tags.unused.0));
    for method in [Method::PUT, Method::PUT, Method::DELETE, Method::DELETE] {
        let answer = send(&app, &a.member, method.clone(), &on, Value::Null).await?;
        assert_eq!(answer.status, StatusCode::OK, "{method} {answer:?}");
        let now: TagsOfPage = answer.json()?;
        let has_it = now.tags.iter().any(|tag| tag.as_str() == "Someday");
        assert_eq!(has_it, method == Method::PUT);
    }
    for _ in 0..2 {
        let answer = send(&app, &a.admin, Method::DELETE, &of, Value::Null).await?;
        assert_eq!(answer.status, StatusCode::NO_CONTENT);
    }
    // To take it off is still fine, and to put it on is not.
    let answer = send(&app, &a.member, Method::DELETE, &on, Value::Null).await?;
    assert_eq!(answer.json::<TagsOfPage>()?.was, None);
    let answer = send(&app, &a.member, Method::PUT, &on, Value::Null).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    db.close().await
}

#[tokio::test]
async fn a_page_takes_ten_other_names() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let page = PageWorld::create(&db, a).await?.child;
    let at = uri(a, &format!("/pages/{}", page.0));
    let edit = |names: Vec<String>| json!({ "other_names": names });
    let several = |count: usize| (0..count).map(|n| format!("Name {n}")).collect();
    let many = send(&app, &a.member, Method::PATCH, &at, edit(several(11))).await?;
    assert_eq!(many.refused_as()?, (400, ApiErrorCode::BadRequest));
    let ten = send(&app, &a.member, Method::PATCH, &at, edit(several(10))).await?;
    let ten: Page = ten.json()?;
    assert_eq!(ten.other_names.len(), 10);
    assert_eq!(ten.title.as_str(), "Budget");
    db.close().await
}
