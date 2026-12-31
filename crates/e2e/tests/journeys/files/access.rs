//! Access that is taken away while a file is on its way.

use anyhow::{Context as _, Result};
use zettel_e2e::Stage;

use super::slow::Slow;
use super::{CHUNK, content, upload};
use zettel_api::SessionList;

/// 80 MiB. Somebody who reads four a second has half of it when it is looked at again, and the network holds
/// some more.
const SIZE: usize = 320 * CHUNK;
const MOST: usize = SIZE / 4 * 3;

#[tokio::test]
async fn a_download_ends_soon_after_its_reader_may_not_read_it_any_more() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (owner, page) = (stage.member(&a.owner)?, stage.pages.root);
    let file = upload(&owner, page, content(SIZE)).await?.id;
    let elsewhere = a.admin.elsewhere(stage.db.pool()).await?;
    let (signs_out, removed) = (stage.member(&elsewhere)?, stage.member(&a.member)?);
    let mut downloads = Vec::new();
    for who in [&signs_out, &removed, &owner] {
        let mut download = Slow::download(who, page, file).await?;
        assert_eq!(download.status().await?, 200);
        download.trickle(CHUNK).await?;
        downloads.push(download);
    }
    let admin = stage.member(&a.admin)?;
    let sessions = admin
        .person()
        .call("list_sessions", &[])
        .get::<SessionList>()
        .await?
        .items;
    let other = sessions
        .iter()
        .find(|session| session.device == zettel_api::SessionDevice::Other);
    let other = other.context("one session")?.id;
    admin.person().call("end_session", &[&other]).done().await?;
    owner.call("remove_member", &[&a.member.id]).done().await?;

    let [mut signed_out, mut out, mut still_there] =
        <[Slow; 3]>::try_from(downloads).ok().context("three")?;
    let (first, second, still) = tokio::try_join!(
        signed_out.trickle(SIZE),
        out.trickle(SIZE),
        still_there.trickle(MOST)
    )?;
    assert!(first < MOST, "{first} bytes after signing out");
    assert!(second < MOST, "{second} bytes after leaving");
    assert!(still >= MOST, "{still} bytes for the owner");
    stage.end().await
}
