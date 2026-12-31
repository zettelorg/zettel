//! How much a program has read, for the person whose token it has: once for each call of a tool.

use anyhow::Result;
use serde_json::json;
use zettel_api::{CommentBody, PartOf, ThreadList, TokenScope};
use zettel_db::Db;
use zettel_server::AppState;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Comments, PageWorld, World, words};

use crate::mcp::Assistant;
use crate::support::{App, config};

/// The tool asks the route once more, for fewer of them, because an answer has less room than a part of the list.
#[tokio::test]
async fn a_list_that_is_too_long_for_one_answer_is_read_once() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let a = &world.a;
    let pages = PageWorld::create(&db, a).await?;
    let state = AppState::new(Db::from_pool(db.pool().clone()), config());
    let app = App::with_state(state.clone());
    let comments = Comments::new(&db, a);
    let long = words(&"word ".repeat(CommentBody::MAX_CHARS / 5));
    let all = PartOf::<ThreadList>::default().limit.get();
    for _ in 0..all {
        comments.thread(pages.root, &a.admin, &long).await?;
    }
    let token = a.api_token(&db, &a.member, TokenScope::Read).await?;
    let assistant = Assistant::new(&app, token);
    // What the fixtures have read is not looked at.
    let counted =
        "SELECT coalesce(sum(pages), 0)::text FROM token_reads WHERE token_id <> $1::uuid";
    let other = a.token.0.to_string();
    // The first part is asked for twice, and the rest is short enough.
    let mut arguments = json!({ "page_id": pages.root });
    for reads in ["1", "2"] {
        let part = assistant.call("list_threads", arguments.clone()).await?;
        let part = part.done()?;
        let shown = part["items"].as_array().map_or(0, Vec::len);
        assert!((1..usize::from(all)).contains(&shown), "{shown}");
        arguments["after"] = part["next"].clone();
        state.store_token_reads().await;
        let stored = db.texts(counted, &[&other]).await?;
        assert_eq!(stored, [Some(reads.to_owned())]);
    }
    assert!(arguments["after"].is_null(), "{arguments}");
    db.close().await
}
