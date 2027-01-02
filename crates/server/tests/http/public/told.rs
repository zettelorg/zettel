//! What a visitor gets while people are told of comments on the pages of the link.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::json;
use zettel_api::{NotificationList, Thread};

use super::{Stage, page};
use crate::tenancy::{send, uri};

/// Everything a visitor can ask about the open page, with the headers that say what it is.
async fn seen(stage: &Stage) -> Result<Vec<(String, StatusCode, Vec<(String, String)>, Vec<u8>)>> {
    let open = stage.public.open;
    let mut all = Vec::new();
    for rest in [
        String::new(),
        page(open),
        format!("{}/below", page(open)),
        page(stage.public.inside),
    ] {
        let answer = stage.visit(&rest).await?;
        let mut headers: Vec<(String, String)> = answer
            .headers
            .iter()
            // Each answer has a date and a number of its own, and one that is packed on its way does not say how long it is.
            .filter(|(name, _)| {
                !matches!(name.as_str(), "date" | "x-request-id" | "content-length")
            })
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        headers.sort();
        all.push((rest, answer.status, headers, answer.body.to_vec()));
    }
    Ok(all)
}

/// What people are told of comments, and whether they have read it, is nothing of what a link shows: a
/// visitor gets the same bytes and the same headers as before.
#[tokio::test]
async fn a_visitor_gets_the_same_with_and_without_notifications() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let open = stage.public.open;
    let before = seen(&stage).await?;
    assert!(
        before
            .iter()
            .all(|(_, status, _, _)| *status == StatusCode::OK),
        "{before:?}"
    );

    // The member comments on the open page and on the one inside, and mentions the owner and the admin.
    for at in [open, stage.public.inside] {
        let text = json!([
            { "type": "text", "text": "Who brings the map? ", "marks": [] },
            { "type": "mention", "id": null, "user_id": a.owner.id.0 },
            { "type": "mention", "id": null, "user_id": a.admin.id.0 },
        ]);
        let new = json!({ "text": text });
        let threads = uri(a, &format!("/pages/{}/threads", at.0));
        let begun = send(&stage.app, &a.member, Method::POST, &threads, new).await?;
        assert_eq!(begun.status, StatusCode::CREATED);
        let thread: Thread = begun.json()?;
        let answer = json!({ "text": [{ "type": "text", "text": "I do.", "marks": [] }] });
        let comments = uri(
            a,
            &format!("/pages/{}/threads/{}/comments", at.0, thread.id.0),
        );
        let answered = send(&stage.app, &a.owner, Method::POST, &comments, answer).await?;
        assert_eq!(answered.status, StatusCode::CREATED, "{:?}", answered.body);
    }
    let told = send(
        &stage.app,
        &a.owner,
        Method::GET,
        &uri(a, "/notifications"),
        json!(null),
    )
    .await?;
    let told: NotificationList = told.json()?;
    assert_eq!(told.items.len(), 2);
    let unread = seen(&stage).await?;
    assert_eq!(unread, before, "with notifications that nobody has read");

    let through = json!({ "through": told.items[0].id.0 });
    let marked = send(
        &stage.app,
        &a.owner,
        Method::PUT,
        &uri(a, "/notifications/read"),
        through,
    )
    .await?;
    assert_eq!(marked.status, StatusCode::OK);
    assert_eq!(
        seen(&stage).await?,
        before,
        "with notifications that were read"
    );
    stage.db.close().await
}
