//! Agreeing that anybody may read a page, which only a person at a browser can do.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use zettel_api::{ApiErrorCode, Page, TokenScope};
use zettel_test_support::fixtures::Tree;

use super::{Stage, page, visit};
use crate::support::Answer;
use crate::tenancy::{send, uri};

#[tokio::test]
async fn a_move_that_makes_a_page_public_is_refused_until_somebody_agrees() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let moved = Tree::new(&stage.db, a)
        .page(stage.pages.team.top(), "Beside")
        .await?;
    let at = uri(a, &format!("{}/move", page(moved)));
    let agreed = format!("{at}?public=accept");
    let there = json!({ "in": "page", "page_id": stage.public.open });
    let to = json!({ "parent": there, "order": { "to": "last" }, "access_change": "accept" });
    let is_read = async || -> Result<bool> {
        let read = visit(&stage.app, &stage.public.secret, &page(moved)).await?;
        Ok(read.status == StatusCode::OK)
    };

    let token = a.api_token(&stage.db, &a.owner, TokenScope::Full).await?;
    let by_program = async |at: &str| -> Result<Answer> {
        let call = stage.app.call(Method::POST, at).json(to.to_string());
        let token = format!("Bearer {token}");
        call.header(header::AUTHORIZATION, token).send().await
    };
    for at in [&at, &agreed] {
        let refused = by_program(at).await?;
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::WouldBePublic));
        // Whoever may only edit it hears that it takes more.
        let refused = send(&stage.app, &a.member, Method::POST, at, to.clone()).await?;
        assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    }
    let refused = send(&stage.app, &a.owner, Method::POST, &at, to.clone()).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::WouldBePublic));
    assert!(!is_read().await?);

    let done = send(&stage.app, &a.owner, Method::POST, &agreed, to).await?;
    assert_eq!(done.status, StatusCode::OK);
    assert!(done.json::<Page>()?.node.is_public);
    assert!(is_read().await?);
    stage.db.close().await
}
