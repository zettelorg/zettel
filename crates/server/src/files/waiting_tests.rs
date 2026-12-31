use anyhow::Result;
use zettel_api::FileName;
use zettel_db::Refusal;
use zettel_doc::media::MediaType;
use zettel_test_support::until;

use super::*;
use crate::content::testing::Stage;

/// A file without a byte in it, which is one all the same.
async fn arrived(stage: &Stage) -> Result<WaitsForPage> {
    let db = stage.state.db();
    let name = FileName::try_from("a.txt".to_owned())?;
    let file = db.begin_ahead(&stage.scope, name, 0_u64).await?;
    let nothing = zettel_db::files::Stored {
        size: 0,
        sha256: zettel_db::files::Sha256Hash([7; 32]),
        media: MediaType::Unknown,
    };
    Ok(db.finish_ahead(file, nothing).await?)
}

/// Whether nothing takes room any more that is on no page.
async fn is_all_given_back(stage: &Stage) -> Result<bool> {
    let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    Ok(stage.test_db.texts(left, &[]).await?.is_empty())
}

#[tokio::test]
async fn one_request_has_the_file_and_gives_it_back_unless_it_may_be_stored() -> Result<()> {
    let stage = Stage::new().await?;
    let waiting = Waiting::keep(&stage.state, arrived(&stage).await?);
    assert!(waiting.is_there());
    let taken = waiting.take();
    assert!(taken.is_some() && !waiting.is_there());
    assert!(waiting.take().is_none());
    // Its text was too long, for example.
    drop(taken);
    assert!(waiting.is_there() && !is_all_given_back(&stage).await?);
    // Nothing was stored for sure.
    let refused = async || Err::<(), _>(DbError::Refused(Refusal::NO_ROOM));
    let ended = stored_by(waiting.take().into_iter().collect(), refused()).await;
    assert!(ended.is_err() && waiting.is_there());
    // Nobody knows, and so it is when nobody waits for the end.
    let unknown = async || Err::<(), _>(DbError::OutcomeUnknown(anyhow::anyhow!("lost")));
    let ended = stored_by(waiting.take().into_iter().collect(), unknown()).await;
    assert!(ended.is_err() && !waiting.is_there());
    let other = Waiting::keep(&stage.state, arrived(&stage).await?);
    let mut given_up = Box::pin(stored_by(
        other.take().into_iter().collect(),
        std::future::pending::<Result<(), DbError>>(),
    ));
    assert!(futures_util::poll!(&mut given_up).is_pending());
    drop(given_up);
    assert!(waiting.take().is_none() && other.take().is_none());
    until("their room is free", async || {
        is_all_given_back(&stage).await
    })
    .await?;
    stage.close().await
}

/// The request that waits for a file is often quicker than the task that looks after it.
#[tokio::test]
async fn a_file_that_is_taken_at_once_can_come_back() -> Result<()> {
    let stage = Stage::new().await?;
    let waiting = Waiting::keep(&stage.state, arrived(&stage).await?);
    let taken = waiting.take();
    // The task looks for the first time.
    tokio::task::yield_now().await;
    drop(taken);
    assert!(waiting.is_there());
    stage.close().await
}

/// Ten slow files take longer than one of them may wait, and all have to be there at one moment.
#[tokio::test]
async fn a_file_stays_for_as_long_as_somebody_asks_for_it() -> Result<()> {
    let stage = Stage::new().await?;
    let waiting = Waiting::keep(&stage.state, arrived(&stage).await?);
    assert!(waiting.stays_until().is_some());
    if let Place::Here { until, .. } = &mut *waiting.place() {
        *until = Instant::now();
    }
    assert!(waiting.stays_until().is_none());
    waiting.is_asked_for();
    assert!(waiting.stays_until().is_some());
    // Also in the hands of somebody.
    let taken = waiting.take();
    assert!(taken.is_some() && waiting.stays_until().is_some());
    stage.close().await
}

/// Nobody could free the room of a file that nobody sees.
#[tokio::test]
async fn a_file_that_nobody_takes_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let files = [arrived(&stage).await?, arrived(&stage).await?];
    let [one, other] = files.map(|file| Waiting::keep(&stage.state, file));
    let taken = other.take();
    stage.state.shutdown().cancel();
    until("nothing waits any more", async || Ok(!one.is_there())).await?;
    assert!(one.take().is_none());
    // Nor does one come back after that.
    let is_over = async || Ok(matches!(*other.place(), Place::Over));
    until("the other place is closed too", is_over).await?;
    drop(taken);
    assert!(!other.is_there());
    until("their room is free", async || {
        is_all_given_back(&stage).await
    })
    .await?;
    stage.close().await
}
