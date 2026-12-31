//! Imports that end before all their pages are there.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, ImportLeft, ImportProblem, ImportStatus};
use zettel_db::imports::Progress;

use super::support::{Stage, note, page_of, put, read_note, report};
use crate::support::run;
use crate::tenancy::code;

const BLOBS: &str = "SELECT state FROM blobs ORDER BY state";

#[tokio::test]
async fn whoever_cancels_keeps_the_pages_that_are_there() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, admin) = (&stage.world.a.member, &stage.world.a.admin);
    let items = [note(0, "a", None), note(1, "b", None)];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    let first = [page_of(&items[0], &[root])?];
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &first)
        .await?;
    // The files of the next pages are on their way.
    let room = stage.db.take_import_room(&job, &[5]).await?;
    let room = room.context("it runs")?;
    put(&room[0], b"bytes").await?;

    let scope = stage.scope(admin).await?;
    stage.db.cancel_import(&scope, import).await?;
    let cancelled = ImportStatus::Cancelled {
        left: ImportLeft::Pages {
            root_page_id: root,
            made: 1,
            record_mib: 1,
        },
    };
    assert_eq!(stage.import(member, import).await?.status, cancelled);
    assert!(
        stage.texts(BLOBS).await?.is_empty(),
        "archive and files are gone"
    );
    let second = [page_of(&items[1], &[root])?];
    let late = stage
        .db
        .commit_import_pages(&stage.writer, &job, &second)
        .await?;
    assert_eq!(late, Progress::Over);
    assert!(stage.db.take_import_room(&job, &[1]).await?.is_none());
    assert_eq!(stage.db.finish_import(&job).await?, Progress::Over);
    assert!(!stage.db.is_import_due(&job).await?);
    assert_eq!(
        stage.imported().await?,
        ["Title of a in Imported from Trilium"]
    );
    stage.settle_links().await?;
    // It stays as it is.
    stage.db.cancel_import(&scope, import).await?;
    assert_eq!(stage.import(member, import).await?.status, cancelled);
    assert!(stage.db.claim_import(&stage.writer).await?.is_none());

    // One that was not started has made nothing, and leaves nothing.
    let waiting = stage.ready(member, &items).await?;
    stage
        .db
        .cancel_import(&stage.scope(member).await?, waiting)
        .await?;
    let nothing = ImportStatus::Cancelled {
        left: ImportLeft::Nothing,
    };
    assert_eq!(stage.import(member, waiting).await?.status, nothing);
    let left = "SELECT count(*)::text FROM import_items WHERE import_id = $1::uuid";
    let left = stage.test_db.texts(left, &[&waiting.0.to_string()]).await?;
    assert_eq!(left, [Some("0".to_owned())]);
    stage.end().await
}

/// Whatever happens to the person in whose name it runs, it makes no page any more that they could not make.
#[tokio::test]
async fn an_import_can_do_no_more_than_its_owner_can_now() -> Result<()> {
    let losses = [
        (
            "DELETE FROM memberships WHERE user_id = $1",
            ApiErrorCode::Forbidden,
        ),
        (
            "UPDATE users SET disabled_at = now() WHERE id = $1",
            ApiErrorCode::Forbidden,
        ),
        (
            "UPDATE imports SET created_by = NULL WHERE created_by = $1",
            ApiErrorCode::Forbidden,
        ),
        (
            "UPDATE memberships SET role = 'guest' WHERE user_id = $1",
            ApiErrorCode::NotFound,
        ),
    ];
    for (loss, refused) in losses {
        let stage = Stage::new().await?;
        let member = &stage.world.a.member;
        let items = [note(0, "a", None)];
        let import = stage.ready(member, &items).await?;
        let (job, root) = stage.started(member, import).await?;
        // What else refers to them is not what this is about.
        for sql in [
            "DELETE FROM api_tokens WHERE user_id = $1::uuid",
            "DELETE FROM pages WHERE created_by = $1::uuid AND title <> 'Imported from Trilium'",
            "DELETE FROM spaces WHERE owner_id = $1::uuid",
        ] {
            stage.test_db.run(sql, &[&member.id.0.to_string()]).await?;
        }
        run(stage.test_db.pool(), loss, member).await?;
        let pages = [page_of(&items[0], &[root])?];
        let made = stage
            .db
            .commit_import_pages(&stage.writer, &job, &pages)
            .await;
        assert_eq!(code(made), Some(refused), "{loss}");
        let room = stage.db.take_import_room(&job, &[1]).await;
        assert!(room.is_err() || loss.contains("guest"), "{loss}");
        let failed = stage.db.fail_import(&job, ImportProblem::PlaceLost).await?;
        assert_eq!(failed, Progress::Stored);
        let failed = ImportStatus::Failed {
            problem: ImportProblem::PlaceLost,
            left: ImportLeft::Pages {
                root_page_id: root,
                made: 0,
                record_mib: 1,
            },
        };
        let admin = &stage.world.a.admin;
        assert_eq!(stage.import(admin, import).await?.status, failed);
        assert!(stage.imported().await?.is_empty());
        stage.end().await?;
    }
    Ok(())
}

/// The workspace is only marked at first, and all rows of the import are still there.
#[tokio::test]
async fn an_import_ends_quietly_with_its_workspace() -> Result<()> {
    let stage = Stage::new().await?;
    let (owner, items) = (&stage.world.a.owner, [note(0, "a", None)]);
    let import = stage.ready(owner, &items).await?;
    let (job, root) = stage.started(owner, import).await?;
    let room = stage.db.take_import_room(&job, &[5]).await?;
    let room = room.context("it runs")?;
    delete_workspace(&stage).await?;
    assert!(put(&room[0], b"bytes").await.is_err());
    assert_eq!(stage.texts(BLOBS).await?, ["archive", "uploading"]);
    assert!(!stage.db.is_import_due(&job).await?);
    let pages = [page_of(&items[0], &[root])?];
    let made = stage
        .db
        .commit_import_pages(&stage.writer, &job, &pages)
        .await?;
    let finished = stage.db.finish_import(&job).await?;
    let failed = stage.db.fail_import(&job, ImportProblem::Internal).await?;
    assert_eq!([made, finished, failed], [Progress::Over; 3]);
    assert!(stage.db.take_import_room(&job, &[1]).await?.is_none());
    is_removed(stage).await
}

#[tokio::test]
async fn an_analysis_ends_quietly_with_its_workspace() -> Result<()> {
    let stage = Stage::new().await?;
    let items = [note(0, "a", None), note(1, "b", None)];
    stage.upload(&stage.world.a.member).await?;
    let job = stage.job().await?;
    let stored = stage.db.store_import_items(&job, &items[..1]).await?;
    assert_eq!(stored, Progress::Stored);
    delete_workspace(&stage).await?;
    assert!(!stage.db.is_import_due(&job).await?);
    let stored = stage.db.store_import_items(&job, &items[1..]).await?;
    let listed = stage.db.finish_listing(&job, &report(&[])?).await?;
    let read = [read_note(&items[0])];
    let read = stage.db.store_read_notes(&job, &read).await?;
    let ready = stage.db.finish_analysis(&job).await?;
    let failed = stage.db.fail_import(&job, ImportProblem::Unsafe).await?;
    assert_eq!([stored, listed, read, ready, failed], [Progress::Over; 5]);
    let notes = "SELECT ordinal::text FROM import_items";
    assert_eq!(stage.texts(notes).await?, ["0"], "nothing is added");
    is_removed(stage).await
}

async fn delete_workspace(stage: &Stage) -> Result<()> {
    let owner = stage.scope(&stage.world.a.owner).await?;
    let slug = stage.world.a.slug.clone().try_into()?;
    stage.db.delete_workspace(&owner, &slug).await?;
    assert!(
        !stage
            .texts("SELECT id::text FROM imports")
            .await?
            .is_empty()
    );
    // Not by this server, nor by the next one.
    assert!(stage.db.claim_import(&stage.writer).await?.is_none());
    Ok(())
}

/// Nothing holds up the removal, and it leaves nothing.
async fn is_removed(stage: Stage) -> Result<()> {
    assert_eq!(stage.db.remove_deleted().await?.count, 1);
    for left in [
        "SELECT id::text FROM imports",
        "SELECT title FROM import_items",
        BLOBS,
    ] {
        assert!(stage.texts(left).await?.is_empty(), "{left}");
    }
    stage.end().await
}

/// The bytes of a server that was killed in the middle of a batch would count for ever.
#[tokio::test]
async fn what_a_batch_left_behind_goes_before_the_next_one() -> Result<()> {
    let stage = Stage::new().await?;
    let member = stage.world.a.member.clone();
    let import = stage.ready(&member, &[note(0, "a", None)]).await?;
    let (job, _) = stage.started(&member, import).await?;
    let room = stage.db.take_import_room(&job, &[5, 7]).await?;
    let room = room.context("it runs")?;
    put(&room[0], b"bytes").await?;
    // Nobody hears of it any more.
    stage.db.close().await;
    drop(room);
    let stage = stage.restarted().await?;
    let job = stage.job().await?;
    assert_eq!(
        stage.texts(BLOBS).await?,
        ["archive", "uploading", "uploading"]
    );
    stage.db.drop_import_leftovers(&job).await?;
    assert_eq!(stage.texts(BLOBS).await?, ["archive"]);
    stage.end().await
}
