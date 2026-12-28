//! What the assistant of the server gets of the text of a page: it is told of nobody, and it leaves a page
//! that cannot be read as it found it.

use std::time::Duration;

use anyhow::{Result, bail, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, PageId};
use zettel_test_support::fixtures::AssistantWorld;

use super::support::{Stage, until};
use crate::support::{Answer, whole_rows};

/// The member has agreed, and the team space is open.
async fn with_assistant(stage: &Stage) -> Result<()> {
    let (db, a) = (&stage.db, &stage.world.a);
    let assistant = AssistantWorld::create(db, a).await?;
    assistant.agree(db, a, &a.member).await?;
    AssistantWorld::open(db, stage.pages.team.id).await
}

/// As the assistant of the member.
async fn asked(stage: &Stage, page: PageId, rest: &str) -> Result<Answer> {
    let app = stage.app.as_the_assistant();
    let call = app.call(Method::GET, &stage.uri(page, rest));
    call.cookie(stage.member()).undescribed().await
}

/// A server that starts settles the pages that are behind, here those that the fixtures wrote. That is over when
/// none is behind and nothing is written for a while. After it the server writes what somebody asks of it, and
/// looks at all pages again in an hour.
async fn at_rest(stage: &Stage) -> Result<()> {
    let db = stage.app.state()?.db();
    until(async || Ok(db.bodies_behind(None, 1).await?.is_empty())).await?;
    let mut last = whole_rows(&stage.db).await?;
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = whole_rows(&stage.db).await?;
        if now == last {
            return Ok(());
        }
        last = now;
    }
    bail!("the server goes on writing")
}

/// The server finds out that a page cannot be read when somebody reads it. It writes that down for a person
/// who asks what is left of it, and then nobody types on the page any more: not for the assistant.
#[tokio::test]
async fn a_page_that_cannot_be_read_is_left_as_it_is_by_the_assistant() -> Result<()> {
    let stage = Stage::new().await?;
    with_assistant(&stage).await?;
    let page = stage.pages.extended;
    stage.blocks(page).await?;
    at_rest(&stage).await?;
    let at = page.0.to_string();
    for sql in [
        "UPDATE page_doc SET snapshot = 'nonsense' WHERE page_id = $1::uuid",
        // Or it would be read from there.
        "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1::uuid",
    ] {
        ensure!(stage.db.run(sql, &[&at]).await? == 1, "{sql}");
    }
    let before = whole_rows(&stage.db).await?;
    let forbidden = (403, ApiErrorCode::Forbidden);
    let damaged = ApiErrorCode::PageDamaged;
    // What is left of it is for a person to ask.
    assert_eq!(
        asked(&stage, page, "/recovery").await?.refused_as()?,
        forbidden
    );
    // Whatever else it may ask about a page.
    for rest in ["/markdown", "/body"] {
        assert_eq!(
            asked(&stage, page, rest).await?.refused_as()?.1,
            damaged,
            "{rest}"
        );
    }
    for rest in ["", "/backlinks", "/files", "/audience", "/tags"] {
        let answer = asked(&stage, page, rest).await?;
        ensure!(answer.status.is_success(), "{rest}: {answer:?}");
    }
    let after = whole_rows(&stage.db).await?;
    let different: Vec<_> = before.symmetric_difference(&after).collect();
    ensure!(different.is_empty(), "a row is different: {different:?}");

    // The member asks, and now it is written down.
    let member = stage.member();
    let offered = stage.ask(member, Method::GET, (page, "/recovery"), Value::Null);
    ensure!(offered.await?.status.is_success(), "nothing is offered");
    ensure!(
        whole_rows(&stage.db).await? != before,
        "nothing is written down"
    );
    stage.close().await
}

/// Whoever is mentioned was not asked whether a provider may know of them.
#[tokio::test]
async fn a_mention_tells_the_assistant_neither_a_name_nor_an_account() -> Result<()> {
    let stage = Stage::new().await?;
    with_assistant(&stage).await?;
    let (page, admin) = (stage.pages.root, stage.world.a.admin.id.0.to_string());
    let named = "UPDATE users SET display_name = 'PERSON-ADMIN' WHERE id = $1::uuid";
    stage.db.run(named, &[&admin]).await?;
    let blocks = json!([{ "id": null, "indent": 0, "content": { "type": "paragraph", "text": [
        { "type": "text", "text": "Ask ", "marks": [] },
        { "type": "mention", "id": "m1", "user_id": admin },
        { "type": "text", "text": " about it", "marks": [] },
    ] } }]);
    let written = stage.write_blocks(page, json!({ "mode": "append", "blocks": blocks }));
    ensure!(written.await?.status.is_success(), "not written");

    let member = stage.member();
    for rest in ["/markdown", "/body"] {
        let own = stage
            .ask(member, Method::GET, (page, rest), Value::Null)
            .await?;
        let own = String::from_utf8_lossy(&own.body).into_owned();
        ensure!(own.contains(&admin), "the member reads {own}");
        let answer = asked(&stage, page, rest).await?;
        ensure!(answer.status.is_success(), "{rest}: {answer:?}");
        let told = String::from_utf8_lossy(&answer.body).into_owned();
        ensure!(told.contains("Ask ") && told.contains("@Someone"), "{told}");
        ensure!(
            !told.contains(&admin)
                && !told.contains("PERSON-ADMIN")
                && !told.contains("zettel:user"),
            "{rest} names somebody: {told}"
        );
    }
    stage.close().await
}
