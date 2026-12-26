//! The time limit of a request, on a handler that waits for somebody else's lock.

use std::pin::pin;
use std::time::{Duration, Instant};

use anyhow::Result;
use axum::http::Method;
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use crate::support::App;

/// Locks an account for two seconds.
const HOLD: &str = "WITH held AS MATERIALIZED (SELECT id FROM users WHERE id = $1::uuid FOR UPDATE)
                    SELECT pg_sleep(2)::text FROM held";

/// What it wanted to do does not happen later either. In production the database ends such a wait
/// after 5 seconds, but it must not be the only one that does, so the tests' pool has no limit.
#[tokio::test]
async fn a_handler_that_waits_for_a_lock_is_given_up() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let ana = &world.both;
    let id = ana.id.0.to_string();
    let rename = |name: &str| {
        let call = app.call(Method::PATCH, "/api/me").cookie(ana);
        call.json(format!(r#"{{"display_name":"{name}"}}"#)).send()
    };
    let began = Instant::now();
    let id = [id.as_str()];
    let request = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let mut request = pin!(rename("Later"));
        let waits = tokio::time::timeout(Duration::from_millis(500), &mut request).await;
        assert!(waits.is_err(), "it did not wait");
        // It has its connection and waits for the lock. From here on, waiting for the clock takes no
        // time.
        tokio::time::pause();
        let answer = request.await;
        tokio::time::resume();
        (answer, began.elapsed())
    };
    let (held, (answer, took)) = tokio::join!(db.texts(HOLD, &id), request);
    held?;
    let answer = answer?;
    assert_eq!(answer.refused_as()?, (504, ApiErrorCode::OutcomeUnknown));
    let why = answer.error()?.message;
    assert!(why.contains("took too long"), "another limit: {why}");
    assert!(took < Duration::from_secs(2), "it waited for the lock");

    tokio::time::sleep(Duration::from_millis(300)).await;
    let name = "SELECT display_name FROM users WHERE id = $1::uuid";
    assert_eq!(db.texts(name, &id).await?, [Some("Both".to_owned())]);
    // Nothing is left that holds the lock.
    assert_eq!(rename("Now").await?.status, 200);
    assert_eq!(db.texts(name, &id).await?, [Some("Now".to_owned())]);
    db.close().await
}
