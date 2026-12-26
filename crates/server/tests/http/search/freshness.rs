//! An answer follows what happens in the workspace.

use anyhow::Result;
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{Page, PageId, SearchResponse};
use zettel_test_support::fixtures::TagWorld;

use super::{Library, filtered, query, titles};

fn has(page: PageId) -> impl Fn(&SearchResponse) -> bool {
    move |answer| answer.hits.iter().any(|hit| hit.page.id == page)
}

fn has_not(page: PageId) -> impl Fn(&SearchResponse) -> bool {
    move |answer| !has(page)(answer)
}

/// Everything that changes what a search finds, one after the other, while the index is open.
#[tokio::test]
async fn whatever_changes_is_found_by_what_it_is_now() -> Result<()> {
    let library = Library::new().await?;
    let (a, p) = (&library.world.a, &library.pages);
    let tags = TagWorld::create(&library.db, a, p).await?;
    let (member, owner) = (&a.member, &a.owner);
    assert_eq!(library.titles(member, &query("harbour")).await?, [""; 0]);

    let new = json!({
        "parent": { "in": "space", "space_id": p.team.id }, "order": { "to": "last" },
        "title": "Harbour walk", "icon": null,
    });
    let made = library.act(member, Method::POST, "/pages", new).await?;
    let page = made.json::<Page>()?.node.id;
    let at = |rest: &str| format!("/pages/{}{rest}", page.0);
    library.until(member, &query("harbour"), has(page)).await?;

    let renamed = json!({ "edit": "set_title", "title": "Lighthouse walk" });
    library.act(member, Method::PATCH, &at(""), renamed).await?;
    library
        .until(member, &query("lighthouse"), has(page))
        .await?;
    library
        .until(member, &query("harbour"), has_not(page))
        .await?;

    let named = json!({ "edit": "set_other_names", "names": ["Leuchtturm"] });
    library.act(member, Method::PATCH, &at(""), named).await?;
    library
        .until(member, &query("leuchtturm"), has(page))
        .await?;

    let tag = format!("{}/{}", at("/tags"), tags.unused.0);
    let tagged = filtered("", &json!([{ "filter": "tag", "tag_id": tags.unused }]));
    library.act(member, Method::PUT, &tag, Value::Null).await?;
    library.until(member, &tagged, has(page)).await?;
    library
        .act(member, Method::DELETE, &tag, Value::Null)
        .await?;
    assert!(has_not(page)(&library.search(member, &tagged).await?));

    // Trash and access are the database's to say, so they do not take a moment.
    library
        .act(member, Method::POST, &at("/trash"), Value::Null)
        .await?;
    assert!(has_not(page)(
        &library.search(member, &query("lighthouse")).await?
    ));
    let back = json!({ "to": "original" });
    library
        .act(member, Method::POST, &at("/restore"), back)
        .await?;
    library
        .until(member, &query("lighthouse"), has(page))
        .await?;
    let only_me = json!({ "keep": "only_me" });
    library
        .act(owner, Method::POST, &at("/access/restrict"), only_me)
        .await?;
    assert!(has_not(page)(
        &library.search(member, &query("lighthouse")).await?
    ));
    library
        .until(owner, &query("lighthouse"), has(page))
        .await?;
    assert_eq!(
        titles(&library.search(owner, &query("leuchtturm")).await?),
        ["Lighthouse walk"]
    );
    library.close().await
}
