//! How much of a page a visitor is given at once.

use anyhow::{Context as _, Result};
use zettel_api::PublicLinkSecret;
use zettel_db::SecretHash;
use zettel_db::body::Within;
use zettel_test_support::fixtures::PublicWorld;

use crate::tree::support::Stage;

/// Whoever has memory for less than a text learns how long it is, and gets nothing of it.
#[tokio::test]
async fn a_text_that_is_longer_than_wanted_is_not_read() -> Result<()> {
    let stage = Stage::new().await?;
    let public = PublicWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    let secret = SecretHash::of(&PublicLinkSecret::try_from(public.secret)?);
    let visitor = stage.db.visitor(&secret).await?;
    let read = async |most| stage.db.visited_blocks(&visitor, public.open, most).await;
    let Some(Within::Longer(bytes)) = read(10).await? else {
        anyhow::bail!("it was read");
    };
    let whole = read(bytes).await?.and_then(Within::whole);
    assert_eq!(whole.context("it fits")?.json().len(), bytes);
    let more = read(bytes - 1).await?;
    assert!(matches!(more, Some(Within::Longer(said)) if said == bytes));
    assert!(
        stage
            .db
            .visited_blocks(&visitor, public.inside, 10)
            .await?
            .is_none(),
        "nobody has written there"
    );
    stage.close().await
}
