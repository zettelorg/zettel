//! The promises of `crates/e2e/src`.

use anyhow::{Context as _, Result};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_e2e::{Stage, until};
use zettel_test_support::container::is_alive;

#[tokio::test]
async fn a_test_that_panics_leaves_no_server_behind() -> Result<()> {
    let (tell, told) = oneshot::channel();
    let mut test = JoinSet::new();
    test.spawn(async move {
        let stage = Stage::new().await.unwrap();
        tell.send(stage.server.id().unwrap()).unwrap();
        panic!("a test that fails");
    });
    let id = told.await?;
    let ended = test.join_next().await.context("no test")?;
    assert!(ended.unwrap_err().is_panic());
    until("gone", async || Ok(!is_alive(id))).await
}
