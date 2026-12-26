//! Something ends in the middle: a connection, the server, the database, or the workspace.

use std::time::{Duration, Instant};

use anyhow::Result;
use tokio::net::TcpStream;
use zettel_api::{ApiErrorCode, Health};
use zettel_e2e::{Person, Settings, Stage, Wire, refused, until};
use zettel_test_support::TestDb;

use super::slow::Slow;
use super::{CHUNK, chunks, content, download, listed, under_way, until_there_are, upload};

#[tokio::test]
async fn an_upload_that_breaks_off_leaves_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let mut broken = Slow::upload(&member, page, 10 * CHUNK).await?;
    broken.send(&content(3 * CHUNK + 9)).await?;
    until_there_are(&stage, 1, 3).await?;
    drop(broken);
    until_there_are(&stage, 0, 0).await?;
    assert!(listed(&member, page).await?.is_empty());
    stage.end().await
}

#[tokio::test]
async fn a_server_that_is_killed_leaves_no_half_file_and_the_next_one_cleans_up() -> Result<()> {
    let mut stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let sent = content(CHUNK + 1);
    let whole = upload(&member, page, sent.clone()).await?;
    let mut half = Slow::upload(&member, page, 10 * CHUNK).await?;
    half.send(&content(4 * CHUNK)).await?;
    until_there_are(&stage, 1, 2 + 4).await?;
    stage.server.kill().await?;

    stage.server = stage.server.settings().clone().start().await?;
    // Stored before that, although no single chunk of it waited for the disk.
    assert_eq!(listed(&member, page).await?, std::slice::from_ref(&whole));
    assert!(download(&member, page, whole.id).await? == sent);
    // It could be somebody's who is still sending, to another server.
    assert_eq!(under_way(&stage).await?, 1);
    let age = "UPDATE blobs SET created_at = now() - interval '25 hours'";
    stage.db.run(age, &[]).await?;
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    until_there_are(&stage, 0, 2).await?;
    assert!(download(&member, page, whole.id).await? == sent);
    stage.end().await
}

#[tokio::test]
async fn a_server_that_is_told_to_stop_gives_uploads_up_in_time() -> Result<()> {
    let mut stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let sent = content(2 * CHUNK);
    let mut nearly = Slow::upload(&member, page, sent.len()).await?;
    nearly.send(&sent[..CHUNK]).await?;
    let mut endless = Slow::upload(&member, page, 10 * CHUNK).await?;
    endless.send(&content(3 * CHUNK)).await?;
    until_there_are(&stage, 2, 4).await?;
    let address = stage.server.settings().address();
    let began = Instant::now();
    stage.server.terminate()?;
    until("it is closed", async || {
        Ok(TcpStream::connect(address).await.is_err())
    })
    .await?;
    // One that is about to end can do so.
    nearly.send(&sent[CHUNK..]).await?;
    assert_eq!(nearly.status().await?, 201);
    assert_eq!(endless.status().await?, 503);
    let ended = stage.server.ends().await?;
    assert!(ended.success(), "{ended}");
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(under_way(&stage).await?, 0);
    stage.db.close().await
}

/// The room of the upload is free again without anybody doing anything about it.
#[tokio::test]
async fn postgres_goes_away_in_the_middle_of_an_upload() -> Result<()> {
    let db = TestDb::new().await?;
    let mut wire = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    let stage = Stage::with(db, &settings).await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let sent = content(CHUNK);
    let whole = upload(&member, page, sent.clone()).await?;
    let mut half = Slow::upload(&member, page, 10 * CHUNK).await?;
    half.send(&content(3 * CHUNK)).await?;
    until_there_are(&stage, 1, 1 + 3).await?;

    wire.cut().await;
    half.send(&content(2 * CHUNK)).await?;
    // Refused, and not left waiting.
    assert_eq!(half.status().await?, 503);
    let refused_now = refused(upload(&member, page, content(9)).await)?;
    assert_eq!(refused_now, ApiErrorCode::Unavailable);
    assert_eq!(under_way(&stage).await?, 1);

    wire.mend().await?;
    until_there_are(&stage, 0, 1).await?;
    let stranger = Person::stranger(stage.server.url())?;
    until("it is ready again", async || {
        Ok(stranger
            .call("get_readiness", &[])
            .get::<Health>()
            .await
            .is_ok())
    })
    .await?;
    assert_eq!(listed(&member, page).await?, std::slice::from_ref(&whole));
    assert!(download(&member, page, whole.id).await? == sent);
    upload(&member, page, content(9)).await?;
    stage.end().await
}

/// Its files go in the background, and also if the server is killed before it has begun with that.
#[tokio::test]
async fn a_workspace_with_many_files_goes_at_once_and_its_bytes_go_for_sure() -> Result<()> {
    let mut stage = Stage::new().await?;
    let a = stage.world.a.clone();
    let (owner, page) = (stage.member(&a.owner)?, stage.pages.root);
    upload(&owner, page, content(60 * CHUNK)).await?;
    // Nobody can delete a chunk while this is there, so what is deleted is deleted later.
    let refuse = [
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'not now'; END $$",
        "CREATE TRIGGER refuse BEFORE DELETE ON blob_chunks FOR EACH ROW EXECUTE FUNCTION refuse()",
    ];
    for sql in refuse {
        stage.db.run(sql, &[]).await?;
    }
    let delete = owner
        .call("delete_workspace", &[])
        .query("confirm", &a.slug);
    delete.done().await?;
    assert_eq!(refused(owner.tree().await)?, ApiErrorCode::NotFound);
    let gone = stage.db.texts(
        "SELECT id::text FROM workspaces WHERE slug = 'a' AND deleted_at IS NULL",
        &[],
    );
    assert!(gone.await?.is_empty(), "its address is free");
    stage
        .server
        .says("cannot clean up files that are gone")
        .await?;
    assert_eq!(chunks(&stage).await?, 60);

    stage.server.kill().await?;
    stage
        .db
        .run("DROP TRIGGER refuse ON blob_chunks", &[])
        .await?;
    stage.server = stage.server.settings().clone().start().await?;
    until_there_are(&stage, 0, 0).await?;
    stage.end().await
}
