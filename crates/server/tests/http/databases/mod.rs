//! Databases over HTTP: which part of a request a refusal names. Who may do what is in the sweep, and what everybody sees in
//! `leaks`.

use anyhow::Result;
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, TokenActivityPage, TokenScope};
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld};
use zettel_test_support::{Seen, until_seen};

use crate::tenancy::{send, send_with_token, uri, world};

#[tokio::test]
async fn a_refusal_names_the_part_that_has_to_change() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let made = DatabaseWorld::create(&db, a, &pages).await?;
    let tasks = |rest: &str| uri(a, &format!("/databases/{}{rest}", made.tasks.0));
    let bad = (400, ApiErrorCode::BadRequest);
    let (post, patch) = (Method::POST, Method::PATCH);
    let number = json!({ "name": "A", "kind": "number", "options": ["B"] });
    let columns = json!({ "title": "Books", "space_id": pages.team.id, "columns": [number] });
    let twice = json!([
        { "page_id": made.seeds, "values": { "Status": "Doing" } },
        { "page_id": made.seeds, "values": { "Paid": true } },
    ]);
    let wrong_row = json!([{ "page_id": made.seeds, "values": { "Status": "Done" } }]);
    let filter = json!([{ "property": "Status", "is": "contains", "value": "Do" }]);
    for (method, at, body, refused, field) in [
        (
            &post,
            uri(a, "/databases"),
            columns,
            bad,
            "columns[0].options",
        ),
        (
            &post,
            uri(a, "/databases"),
            json!({ "title": "Books" }),
            bad,
            "parent_page_id",
        ),
        (
            &post,
            tasks("/columns"),
            json!({ "name": "A" }),
            bad,
            "kind",
        ),
        (
            &post,
            tasks("/columns"),
            json!({ "name": "Status", "kind": "text" }),
            (409, ApiErrorCode::Conflict),
            "name",
        ),
        (
            &post,
            tasks("/columns"),
            json!({ "property": "Genre" }),
            bad,
            "property",
        ),
        (
            &post,
            tasks("/views"),
            json!({ "name": "A", "layout": "board" }),
            bad,
            "group_by",
        ),
        (
            &post,
            tasks("/views"),
            json!({ "name": "A", "filters": filter }),
            bad,
            "filters",
        ),
        (
            &post,
            tasks("/views"),
            json!({ "name": "A", "sorts": [{}] }),
            bad,
            "sorts",
        ),
        (
            &post,
            tasks("/rows"),
            json!({ "title": "A", "values": { "Due": "soon" } }),
            bad,
            "values",
        ),
        (
            &post,
            tasks("/rows"),
            json!({ "title": "A", "after_page_id": made.novel }),
            bad,
            "after_page_id",
        ),
        (
            &patch,
            tasks("/rows"),
            json!({ "rows": twice }),
            bad,
            "rows[1].page_id",
        ),
        (
            &patch,
            tasks("/rows"),
            json!({ "rows": wrong_row }),
            bad,
            "rows",
        ),
        (
            &post,
            tasks("/search"),
            json!({ "from": "2026-05-02", "to": "2026-05-01" }),
            bad,
            "from",
        ),
        (
            &post,
            tasks("/search"),
            json!({ "after": "abc" }),
            bad,
            "after",
        ),
        (
            &post,
            tasks("/search"),
            json!({ "group": "Doing" }),
            bad,
            "group",
        ),
    ] {
        let answer = send(&app, &a.member, method.clone(), &at, body.clone()).await?;
        assert_eq!(answer.refused_as()?, refused, "{body}: {answer:?}");
        let error = answer.error()?;
        assert_eq!(error.field.as_deref(), Some(field), "{body}: {error:?}");
    }
    db.close().await
}

/// What a program did to a database names the database in the list of what tokens did, also where it has made something in it.
/// A new row is a page, and is what its line is about.
#[tokio::test]
async fn what_a_token_did_names_the_page_that_it_is_about() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let made = DatabaseWorld::create(&db, a, &pages).await?;
    let secret = a.api_token(&db, &a.member, TokenScope::Write).await?;
    db.run("DELETE FROM token_activity", &[]).await?;
    let mut row = None;
    for (rest, body) in [
        ("/columns", json!({ "name": "Shade", "kind": "checkbox" })),
        ("/views", json!({ "name": "Mine" })),
        ("/rows", json!({ "title": "Water" })),
    ] {
        let at = uri(a, &format!("/databases/{}{rest}", made.tasks.0));
        let answer = send_with_token(&app, &secret, Method::POST, &at, body).await?;
        row = answer.json::<Value>()?["id"].as_str().map(str::to_owned);
    }
    let at = uri(a, "/token-activity");
    let lines = until_seen("each has its line", async || {
        let lines = send(&app, &a.member, Method::GET, &at, Value::Null).await?;
        let lines = lines.json::<TokenActivityPage>()?.items;
        Ok(if lines.len() == 3 {
            Seen::Yes(lines)
        } else {
            Seen::NotYet(format!("{lines:?}"))
        })
    })
    .await?;
    let about: Vec<_> = lines
        .iter()
        .map(|line| (line.operation.as_str(), line.subject.clone()))
        .collect();
    let database = Some(made.tasks.0.to_string());
    let expected = [
        ("create_row", row),
        ("create_view", database.clone()),
        ("add_column", database),
    ];
    assert_eq!(about, expected);
    db.close().await
}
