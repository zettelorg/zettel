//! Properties and values over HTTP: what is refused, and which part of the request a refusal names. Who may do what is in the
//! sweep, and what everybody sees in `leaks`.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangedValues};
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld};

use crate::tenancy::{send, uri, world};

#[tokio::test]
async fn a_value_that_is_wrong_is_named_with_what_would_be_right() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let made = DatabaseWorld::create(&db, a, &pages).await?;
    let at = uri(a, &format!("/pages/{}/properties", made.seeds.0));
    for (body, field, words) in [
        (json!({}), "values", "say what to change"),
        (
            json!({ "values": { "Status": null } }),
            "values",
            "`\"\"` to take the value away",
        ),
        (
            json!({ "values": { "Status": { "option": "Doing" } } }),
            "values",
            "a value is a text",
        ),
        (
            json!({ "values": { "Status": "Done" } }),
            "values",
            "\"Doing\", \"Waiting\", \"Finished\"",
        ),
        (
            json!({ "values": { "Estimate": "3" } }),
            "values",
            "\"Estimate\": it takes a number",
        ),
        (
            json!({ "values": { "Effort": 3 } }),
            "values",
            "\"Effort\": you can see no property",
        ),
        (
            json!({ "add": { "Kind": "Yard" } }),
            "add",
            "\"Orchard\", \"House\"",
        ),
        (
            json!({ "remove": { "Status": "Doing" } }),
            "remove",
            "it holds one value",
        ),
        (
            json!({ "values": { "Status": "Doing" }, "expected": { "Paid": true } }),
            "expected",
            "the same properties",
        ),
        (
            json!({ "value": { "Status": "Doing" } }),
            "value",
            "did you mean `values`",
        ),
    ] {
        let wrong = send(&app, &a.member, Method::PATCH, &at, body.clone()).await?;
        assert_eq!(
            wrong.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{body}"
        );
        let error = wrong.error()?;
        let named = error.field.as_deref().unwrap_or_default();
        assert!(named.starts_with(field), "{body}: {error:?}");
        assert!(error.message.contains(words), "{body}: {error:?}");
    }
    let late = json!({ "values": { "Status": "Waiting" }, "expected": { "Status": "Finished" } });
    let late = send(&app, &a.member, Method::PATCH, &at, late).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::ValueChanged));
    db.close().await
}

/// What the answer calls `was` is a request, as it is.
#[tokio::test]
async fn a_change_is_undone_with_its_answer() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let made = DatabaseWorld::create(&db, a, &pages).await?;
    let at = uri(a, &format!("/pages/{}/properties", made.seeds.0));
    let before = send(&app, &a.member, Method::GET, &at, Value::Null).await?;
    let all = json!({ "values": {
        "Status": "", "Kind": [], "Estimate": "", "Paid": false, "Due": "", "Remarks": "", "Shop": "", "Who": "", "Goes with": [],
    } });
    let cleared = send(&app, &a.member, Method::PATCH, &at, all).await?;
    assert_eq!(cleared.status, StatusCode::OK, "{cleared:?}");
    let cleared: ChangedValues = cleared.json()?;
    assert!(cleared.values.iter().all(|value| value.value.is_none()));
    let undo = serde_json::to_value(cleared.was)?;
    let undone = send(&app, &a.member, Method::PATCH, &at, undo.clone()).await?;
    assert_eq!(undone.status, StatusCode::OK, "{undone:?}");
    let after = send(&app, &a.member, Method::GET, &at, Value::Null).await?;
    assert_eq!(after.json::<Value>()?, before.json::<Value>()?);
    // Once is enough: it says what it may replace, which is not there any more.
    let status = json!({ "values": { "Status": "Waiting" } });
    send(&app, &a.member, Method::PATCH, &at, status).await?;
    let late = send(&app, &a.member, Method::PATCH, &at, undo).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::ValueChanged));
    db.close().await
}
