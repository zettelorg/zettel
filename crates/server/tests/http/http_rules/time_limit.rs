//! The time limit of a request, on a handler that waits for somebody else's lock.

use std::pin::pin;
use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::Method;
use zettel_api::ApiErrorCode;
use zettel_test_support::fixtures::World;
use zettel_test_support::{TestDb, until_found};

use crate::support::App;

/// Locks an account until the door of the test opens.
const HOLD: &str = "WITH held AS MATERIALIZED (SELECT id FROM users WHERE id = $1::uuid FOR UPDATE)
                    SELECT wait_at_door()::text FROM held";

/// Nobody but the one who asks does anything in the database.
const AT_REST: &str = "SELECT 'yes' WHERE NOT EXISTS (
                         SELECT 1 FROM pg_stat_activity
                          WHERE datname = current_database() AND pid <> pg_backend_pid() AND state <> 'idle')";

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
    let id = [id.as_str()];
    db.shut_door().await?;
    let request = async {
        db.until_at_door(1).await?;
        let mut request = pin!(rename("Later"));
        // It has its connection and waits for the lock.
        tokio::select! {
            answer = &mut request => anyhow::bail!("it did not wait: {:?}", answer?.status),
            waits = db.until_waiting(1) => waits?,
        }
        // From here on, waiting for the clock takes no time. An hour of it is longer than any limit.
        tokio::time::pause();
        let answer = tokio::time::timeout(Duration::from_secs(3600), request).await;
        tokio::time::resume();
        // The account was locked all the while: nothing but a limit of the server has ended the wait.
        db.open_door().await?;
        answer.context("nothing gave it up")?
    };
    let (held, answer) = tokio::join!(db.texts(HOLD, &id), request);
    held?;
    let answer = answer?;
    assert_eq!(answer.refused_as()?, (504, ApiErrorCode::OutcomeUnknown));
    let why = answer.error()?.message;
    assert!(why.contains("took too long"), "another limit: {why}");

    // The lock is free now, and whatever still waited for it has had its turn.
    until_found(&db, AT_REST).await?;
    let name = "SELECT display_name FROM users WHERE id = $1::uuid";
    assert_eq!(db.texts(name, &id).await?, [Some("Both".to_owned())]);
    // Nothing is left that holds the lock.
    assert_eq!(rename("Now").await?.status, 200);
    assert_eq!(db.texts(name, &id).await?, [Some("Now".to_owned())]);
    db.close().await
}
