use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, UserId};
use zettel_db::{ClientInfo, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};

use super::super::{DOWNLOADS_OF_ONE, Files};
use super::*;
use crate::app_error::AppError;

/// A download by the member that is looked at again before every piece, after its first one.
async fn begun(test_db: &TestDb) -> Result<(Download, World, PageWorld)> {
    let world = World::create(test_db).await?;
    let pages = PageWorld::create(test_db, &world.a).await?;
    let bodies = BodyWorld::create(test_db, &world.a, &pages).await?;
    // The smallest file that has more than one piece.
    let more = "WITH large AS (UPDATE blob_chunks SET data = decode(repeat('ab', 262144), 'hex') RETURNING *)
                INSERT INTO blob_chunks SELECT workspace_id, blob_id, 1, 'the end' FROM large";
    test_db.run(more, &[]).await?;
    test_db
        .run("UPDATE blobs SET size_bytes = 262151", &[])
        .await?;
    let db = Db::from_pool(test_db.pool().clone());
    let secret = SessionSecret::parse(&world.a.member.session_token).context("no secret")?;
    let secret = SecretHash::of(&secret);
    let caller = db.principal_by_session(&secret, ClientInfo::default());
    let caller = caller.await?.context("not signed in")?;
    let scope = db.enter(&caller.into(), world.a.id).await?;
    let page = db
        .page_access(&scope, pages.extended, AccessLevel::View)
        .await?;
    let file = db.file_on_page(&page, bodies.file).await?;
    let (start, end) = (0, file.size);
    let turn = Files::default().download(scope.user_id()).await;
    let turn = turn.map_err(|error| anyhow::anyhow!(error))?;
    let mut download = Download::new(&db, page, &file, ByteRange { start, end }, turn);
    download.look_again = Duration::ZERO;
    assert_eq!(download.next().await?.context("no bytes")?.len(), 262_144);
    Ok((download, world, pages))
}

#[tokio::test]
async fn a_download_ends_when_the_file_is_not_theirs_to_read_any_more() -> Result<()> {
    for (change, is_over) in [
        ("SELECT 1", false),
        // Signed out, removed, not allowed on the page any more, and a file that is gone.
        ("DELETE FROM sessions", true),
        ("DELETE FROM memberships WHERE role = 'member'", true),
        ("DELETE FROM access_grants", true),
        ("DELETE FROM files", true),
    ] {
        let test_db = TestDb::new().await?;
        let (mut download, ..) = begun(&test_db).await?;
        test_db.run(change, &[]).await?;
        let next = download.next().await;
        let ended = matches!(next, Err(DbError::Refused(_)));
        assert_eq!(ended, is_over, "{change}: {next:?}");
        drop(download);
        test_db.close().await?;
    }
    Ok(())
}

/// The queries are for downloads that go on for a while, not for every piece.
#[tokio::test]
async fn it_is_looked_at_only_now_and_then() -> Result<()> {
    let test_db = TestDb::new().await?;
    let (mut download, ..) = begun(&test_db).await?;
    download.look_again = LOOK_AGAIN;
    test_db.run("DELETE FROM sessions", &[]).await?;
    assert!(download.next().await?.is_some());
    assert!(download.next().await?.is_none());
    drop(download);
    test_db.close().await
}

#[tokio::test(start_paused = true)]
async fn one_account_has_a_limit_and_waits_a_while_before_it_is_refused() -> Result<()> {
    let files = Files::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let mut turns = Vec::new();
    let began = Instant::now();
    // A page with 60 pictures, all at once.
    for _ in 0..60 {
        turns.push(files.download(ana).await);
    }
    assert!(turns.iter().all(Result::is_ok));
    for _ in 60..DOWNLOADS_OF_ONE.running {
        turns.push(files.download(ana).await);
    }
    assert_eq!(began.elapsed(), Duration::ZERO, "one of them waited");
    let next = files.download(ana).await;
    assert!(
        matches!(next, Err(AppError::RateLimited { .. })),
        "{next:?}"
    );
    assert_eq!(began.elapsed().as_secs(), 20);
    files
        .download(ben)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    // Whoever waits gets there when one ends.
    let (next, ()) = tokio::join!(files.download(ana), async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        turns.pop();
    });
    assert!(next.is_ok(), "{next:?}");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn few_uploads_of_one_account_wait_and_the_rest_is_refused_at_once() -> Result<()> {
    let files = Files::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let running: Vec<_> = futures_util::future::join_all((0..3).map(|_| files.upload(ana))).await;
    assert!(running.iter().all(Result::is_ok));
    let began = Instant::now();
    let more = futures_util::future::join_all((0..20).map(|_| async {
        let turn = files.upload(ana).await;
        (turn.is_err(), began.elapsed().as_secs())
    }));
    let more = more.await;
    let count = |seconds| more.iter().filter(|fate| **fate == (true, seconds)).count();
    assert_eq!((count(0), count(30)), (13, 7), "{more:?}");
    files
        .upload(ben)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    Ok(())
}
