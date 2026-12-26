//! Waiting for something, without guessing how long it takes.

use std::time::Duration;

use anyhow::{Context as _, Result};
use zettel_test_support::TestDb;

/// Longer than anything takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(30);
/// Between two looks.
const MOMENT: Duration = Duration::from_millis(2);

/// Looks again and again until it is so. `what` is for whoever reads why it never was.
///
/// # Errors
///
/// Fails if looking does, or it takes far too long.
pub async fn until(what: &str, mut is_so: impl AsyncFnMut() -> Result<bool>) -> Result<()> {
    let waiting = async {
        while !is_so().await? {
            tokio::time::sleep(MOMENT).await;
        }
        anyhow::Ok(())
    };
    let waited = tokio::time::timeout(PATIENCE, waiting).await;
    waited.with_context(|| format!("it never came to this: {what}"))?
}

/// Waits until a query returns something.
///
/// # Errors
///
/// Fails as [`until`] does.
pub async fn until_found(db: &TestDb, sql: &'static str) -> Result<()> {
    until(sql, async || Ok(!db.texts(sql, &[]).await?.is_empty())).await
}
