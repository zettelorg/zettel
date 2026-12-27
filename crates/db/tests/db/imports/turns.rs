//! Whose import has the next step. Everything here is counted, and nothing is timed.

use anyhow::Result;
use zettel_api::{FileName, ImportId};
use zettel_test_support::fixtures::{Actor, PageWorld};

use super::support::{Stage, note, stored};
use crate::support::scope;

/// Whose turn it is, so many times one after the other.
async fn turns(stage: &Stage, count: usize) -> Result<Vec<ImportId>> {
    let mut turns = Vec::new();
    for _ in 0..count {
        turns.push(stage.job().await?.import_id());
    }
    Ok(turns)
}

/// An archive that was uploaded to the other workspace.
async fn next_door(stage: &Stage, who: &Actor) -> Result<ImportId> {
    let scope = scope(&stage.db, who, stage.world.b.id).await?;
    let name = FileName::try_from("notes.zip".to_owned())?;
    let upload = stage.db.begin_import(&scope, &name, 2).await?;
    let blob = upload.blob();
    let bytes = futures_util::stream::iter([Ok::<_, std::convert::Infallible>("PK".into())]);
    blob.store().put(blob, bytes).await?;
    let import = stage.db.finish_import_upload(&scope, upload, stored(b"PK"));
    Ok(import.await?.id)
}

/// However many imports a workspace has, and however long they take.
#[tokio::test]
async fn workspaces_take_turns_and_not_imports() -> Result<()> {
    let mut stage = Stage::new().await?;
    PageWorld::create(&stage.test_db, &stage.world.b).await?;
    let people = stage.world.a.clone();
    let first = stage.upload(&people.owner).await?.id;
    let second = stage.upload(&people.admin).await?.id;
    let third = stage.upload(&people.member).await?.id;
    // Whoever is there alone has every turn.
    assert_eq!(turns(&stage, 4).await?, [first, second, third, first]);
    let other = next_door(&stage, &stage.world.b.owner).await?;
    let expected = [other, second, other, third, other, first, other, second];
    assert_eq!(turns(&stage, 8).await?, expected);
    // The next server goes on with it.
    stage = stage.restarted().await?;
    assert_eq!(turns(&stage, 3).await?, [other, third, other]);
    stage.end().await
}

/// It has had many turns, and another one has just been uploaded in the same workspace.
#[tokio::test]
async fn a_new_import_is_no_way_to_get_more_turns() -> Result<()> {
    let stage = Stage::new().await?;
    PageWorld::create(&stage.test_db, &stage.world.b).await?;
    let a = &stage.world.a;
    let first = stage.upload(&a.owner).await?.id;
    let other = next_door(&stage, &stage.world.b.owner).await?;
    assert_eq!(turns(&stage, 3).await?, [first, other, first]);
    let new = stage.upload(&a.member).await?.id;
    assert_eq!(turns(&stage, 4).await?, [other, new, other, first]);
    stage.end().await
}

#[tokio::test]
async fn an_import_that_waits_for_its_owner_has_no_turns() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    stage.ready(&a.owner, &[note(0, "a", None)]).await?;
    assert!(stage.db.claim_import(&stage.writer).await?.is_none());
    let other = stage.upload(&a.member).await?.id;
    assert_eq!(turns(&stage, 2).await?, [other, other]);
    stage.end().await
}
