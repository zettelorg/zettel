//! Before anything becomes a page: the archive on its way, and what is found in it.

use std::convert::Infallible;

use anyhow::{Context as _, Result, bail};
use bytes::Bytes;
use futures_util::stream;
use zettel_api::{
    ApiErrorCode, ChangeKey, FileName, ImportLeft, ImportProblem, ImportSkip, ImportStatus,
    ImportWarning, Made, PartOf, ReportedLabels, WIRE_LIMITS, WarningCount, WarningTotal,
};
use zettel_db::imports::{ImportStage, ImportUpload, MOST_TRIES, NewItemState, Progress};
use zettel_db::{DbError, DoneAlready, NamedChange, Refusal};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, note, read_note, report, stored, with_files};
use crate::support::{eventually, principal, refused_as};
use crate::tenancy::code;

const BLOBS: &str = "SELECT state FROM blobs ORDER BY state";

async fn begin(stage: &Stage, who: &Actor, size: u64) -> Result<Result<ImportUpload, DbError>> {
    let name = FileName::try_from("notes.zip".to_owned())?;
    let scope = stage.scope(who).await?;
    Ok(stage.db.begin_import(&scope, &name, size).await)
}

async fn put(upload: &ImportUpload, bytes: &'static [u8]) -> Result<()> {
    let blob = upload.blob();
    let pieces = [Ok::<_, Infallible>(Bytes::from_static(bytes))];
    Ok(blob.store().put(blob, stream::iter(pieces)).await?)
}

#[tokio::test]
async fn an_archive_has_a_limit_of_its_own_and_counts_for_the_workspace() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let limits =
        "UPDATE instance_settings SET max_file_bytes = 1048576, max_import_bytes = 3145728,
                         workspace_quota_bytes = 4194304";
    stage.test_db.run(limits, &[]).await?;
    const MIB: u64 = 1 << 20;
    // Larger than a file may be.
    let upload = begin(&stage, member, 3 * MIB).await??;
    let other = begin(&stage, &stage.world.a.admin, 2 * MIB).await?;
    assert_eq!(refused_as(other), Some(ApiErrorCode::QuotaExceeded));
    drop(upload);
    eventually(async || Ok(stage.texts(BLOBS).await?.is_empty())).await?;
    let too_large = begin(&stage, &stage.world.a.admin, 3 * MIB + 1).await?;
    assert_eq!(refused_as(too_large), Some(ApiErrorCode::PayloadTooLarge));
    let guest = begin(&stage, &stage.world.a.guest, 1).await?;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::Forbidden));
    stage.end().await
}

/// The screen names it before anything is sent.
#[tokio::test]
async fn a_new_server_takes_the_largest_archive_that_is_published() -> Result<()> {
    let stage = Stage::new().await?;
    let most = stage
        .texts("SELECT max_import_bytes::text FROM instance_settings")
        .await?;
    assert_eq!(most, [WIRE_LIMITS.import_bytes.to_string()]);
    stage.end().await
}

/// A browser may send it twice when the answer gets lost.
#[tokio::test]
async fn an_archive_that_was_handed_over_is_named_to_who_asks_again() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let named = NamedChange::new(ChangeKey::generate(), "POST", "/imports", b"");
    let caller = principal(&stage.db, member).await?.naming(Some(named));
    let scope = stage.db.enter(&caller, stage.world.a.id).await?;
    let name: FileName = "notes.zip".to_owned().try_into()?;
    let upload = stage.db.begin_import(&scope, &name, 10).await?;
    assert_eq!(
        stage.db.done_already(&caller).await?,
        None,
        "taking room is not the change"
    );
    put(&upload, b"PK archive").await?;
    let stored = stored(b"PK archive");
    let import = stage
        .db
        .finish_import_upload(&scope, upload, stored)
        .await?;
    let made = Made::Import {
        import_id: import.id,
    };
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made: Some(made) }));
    stage.end().await
}

#[tokio::test]
async fn an_upload_that_breaks_off_fails_and_the_next_one_can_begin() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let upload = begin(&stage, member, 100).await??;
    put(&upload, b"PK half").await?;
    assert_eq!(
        code(begin(&stage, member, 1).await?),
        Some(ApiErrorCode::ImportRunning)
    );
    let short = stage.scope(member).await?;
    let short = stage
        .db
        .finish_import_upload(&short, upload, stored(b"PK half"))
        .await;
    assert!(
        matches!(short, Err(DbError::Internal(_))),
        "less than was announced"
    );
    let failed = "SELECT problem FROM imports WHERE status = 'failed' AND finished_at IS NOT NULL";
    eventually(async || Ok(stage.texts(failed).await? == ["interrupted"])).await?;
    eventually(async || Ok(stage.texts(BLOBS).await?.is_empty())).await?;
    stage.upload(member).await?;
    stage.end().await
}

/// Nobody can tell the server, because it was killed.
#[tokio::test]
async fn uploads_of_the_server_before_end_when_the_next_one_starts() -> Result<()> {
    let stage = Stage::new().await?;
    let old = begin(&stage, &stage.world.a.member, 100).await??;
    put(&old, b"PK half").await?;
    assert_eq!(
        stage.db.end_interrupted_uploads().await?,
        0,
        "it is of this server"
    );
    // Nobody hears of it any more.
    stage.db.close().await;
    drop(old);
    let stage = stage.restarted().await?;
    let (member, owner) = (&stage.world.a.member, &stage.world.a.owner);
    let new = begin(&stage, owner, 10).await??;
    assert_eq!(stage.db.end_interrupted_uploads().await?, 1);
    assert_eq!(stage.texts(BLOBS).await?, ["uploading"]);
    let states = stage
        .texts("SELECT status FROM imports ORDER BY status")
        .await?;
    assert_eq!(states, ["failed", "uploading"]);
    put(&new, b"PK archive").await?;
    let scope = stage.scope(owner).await?;
    let new = stage
        .db
        .finish_import_upload(&scope, new, stored(b"PK archive"))
        .await?;
    assert_eq!(new.status, ImportStatus::Analysing);
    stage.upload(member).await?;
    stage.end().await
}

#[tokio::test]
async fn an_upload_that_is_cancelled_takes_no_more() -> Result<()> {
    let stage = Stage::new().await?;
    let scope = stage.scope(&stage.world.a.member).await?;
    let upload = begin(&stage, &stage.world.a.member, 10).await??;
    let import = stage
        .db
        .imports(&scope, PartOf::default())
        .await?
        .items
        .remove(0);
    assert_eq!(import.status, ImportStatus::Uploading);
    stage.db.cancel_import(&scope, import.id).await?;
    assert!(stage.texts(BLOBS).await?.is_empty());
    assert!(put(&upload, b"PK archive").await.is_err());
    let late = stage
        .db
        .finish_import_upload(&scope, upload, stored(b"PK archive"))
        .await;
    assert!(late.is_err());
    let import = stage.db.import(&scope, import.id).await?;
    assert_eq!(
        import.status,
        ImportStatus::Cancelled {
            left: ImportLeft::Nothing
        }
    );
    stage.end().await
}

/// A server that is killed in between goes on with the next note, and nobody sees any of it before the report is
/// there.
#[tokio::test]
async fn an_analysis_goes_on_where_it_was() -> Result<()> {
    let mut stage = Stage::new().await?;
    let member = stage.world.a.member.clone();
    let import = stage.upload(&member).await?.id;
    let mut warned = note(0, "a", None);
    warned.warnings = vec![WarningCount {
        warning: ImportWarning::LayoutLost,
        count: 2,
    }];
    let (second, read_second) = with_files(
        note(1, "b", Some(0)),
        &[1],
        &[("x", 7), ("y", 7), ("z", 7), ("w", 7)],
    );
    let mut third = note(2, "c", None);
    third.state = NewItemState::Skipped(ImportSkip::UnsupportedType);
    let items = [warned, second, third, note(3, "d", None)];
    for listed in 0..4 {
        let job = stage.job().await?;
        let ImportStage::Listing { listed: before, .. } = job.stage else {
            bail!("{job:?}");
        };
        assert_eq!(usize::try_from(before)?, listed);
        let next = &items[listed..=listed];
        let stored = stage.db.store_import_items(&job, next).await?;
        assert_eq!(stored, Progress::Stored);
        stage = stage.restarted().await?;
    }
    let mut draft = report(&["travel"])?;
    // None may be missing without a word.
    let short = stage.job().await?;
    let refused = stage.db.finish_listing(&short, &draft).await;
    assert!(matches!(refused, Err(DbError::Internal(_))), "{refused:?}");
    draft.notes_in_export = 4;
    draft.warnings = vec![WarningTotal {
        warning: ImportWarning::UnknownFile,
        count: 3,
        notes: 0,
    }];
    let job = stage.job().await?;
    let listed = stage.db.finish_listing(&job, &draft).await?;
    assert_eq!(listed, Progress::Stored);

    let mut read = vec![read_note(&items[0]), read_second, read_note(&items[3])];
    // Two of the attachments of the second note are on the page of the fourth. One of these is a copy, and another one.
    read[1].copies = vec!["w".to_owned(), "z".to_owned()];
    read[2].shows = vec!["x".to_owned(), "w".to_owned()];
    read[2].files = vec![1, 2];
    read[2].warnings = vec![WarningCount {
        warning: ImportWarning::LinkUnresolved,
        count: 5,
    }];
    let mut expected = vec![0, 1, 3];
    for note in &read {
        stage = stage.restarted().await?;
        let job = stage.job().await?;
        assert!(matches!(job.stage, ImportStage::Reading { .. }), "{job:?}");
        let unread = stage.db.unread_notes(&job, 10).await?;
        let ordinals: Vec<_> = unread.iter().map(|it| it.ordinal.0).collect();
        assert_eq!(ordinals, expected);
        expected.remove(0);
        let stored = stage.db.store_read_notes(&job, std::slice::from_ref(note));
        assert_eq!(stored.await?, Progress::Stored);
    }
    let scope = stage.scope(&member).await?;
    let early = stage
        .db
        .import_items(&scope, import, (None, None), PartOf::default());
    assert!(early.await?.items.is_empty(), "nobody sees them yet");

    let job = stage.job().await?;
    assert!(stage.db.unread_notes(&job, 10).await?.is_empty());
    assert_eq!(stage.db.finish_analysis(&job).await?, Progress::Stored);
    let ImportStatus::Ready { report, .. } = stage.import(&member, import).await?.status else {
        bail!("it is not ready");
    };
    let told = report.warnings.iter();
    let told: Vec<_> = told.map(|it| (it.warning, it.count, it.notes)).collect();
    let expected = [
        (ImportWarning::LayoutLost, 2, 1),
        (ImportWarning::LinkUnresolved, 5, 1),
        (ImportWarning::UnknownFile, 3, 0),
    ];
    assert_eq!(told, expected);
    let numbers = (
        report.files,
        report.unlinked_attachments,
        report.copied_attachments,
        report.unresolved_links,
    );
    assert_eq!(numbers, (3, 1, 1, 5));
    assert!(matches!(&report.labels, ReportedLabels::Shown { tags } if tags.len() == 1));
    let unlinked =
        "SELECT ordinal || ' ' || unlinked::text FROM import_items WHERE unlinked <> '{}'";
    assert_eq!(stage.texts(unlinked).await?, ["1 {y}"]);

    let waits = stage.db.claim_import(&stage.writer).await?;
    assert!(waits.is_none(), "it waits for the member");
    // Too late.
    let again = stage.db.finish_analysis(&job).await?;
    let more = [note(4, "e", None)];
    let more = stage.db.store_import_items(&job, &more).await?;
    assert_eq!([again, more], [Progress::Over; 2]);
    let kept = "SELECT source_id FROM import_items ORDER BY ordinal";
    assert_eq!(stage.texts(kept).await?, ["a", "b", "c", "d"]);
    stage.end().await
}

/// What a note needs is what `storage_charge` says of each of its files.
#[tokio::test]
async fn the_room_that_files_need_is_known_before() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (items, read): (Vec<_>, Vec<_>) = [
        with_files(note(0, "a", None), &[1, 70_000], &[("x", 3 << 20)]),
        with_files(note(1, "b", None), &[(1 << 20) + 1], &[]),
    ]
    .into_iter()
    .unzip();
    let import = stage.ready_from(member, (&items, &read), &[]).await?;
    let quota = "UPDATE instance_settings SET workspace_quota_bytes = 10485760";
    stage.test_db.run(quota, &[]).await?;
    let ImportStatus::Ready { room, .. } = stage.import(member, import).await?.status else {
        panic!("not ready");
    };
    // 64 KiB, 128 KiB and 2 MiB. The archive and the record take 64 KiB of the ten each.
    assert_eq!(
        (room.files_mib, room.unlinked_files_mib, room.free_mib),
        (3, 3, 9)
    );
    stage.end().await
}

/// An archive that brings down every server must not do so for ever.
#[tokio::test]
async fn after_some_servers_an_import_is_given_up() -> Result<()> {
    let mut stage = Stage::new().await?;
    let member = stage.world.a.member.clone();
    let import = stage.upload(&member).await?.id;
    let next = "SELECT tries::text FROM imports";
    for tries in 1..=MOST_TRIES {
        // Looking again is no other try.
        stage.job().await?;
        stage.job().await?;
        assert_eq!(stage.texts(next).await?, [tries.to_string()]);
        stage = stage.restarted().await?;
    }
    assert!(stage.db.claim_import(&stage.writer).await?.is_none());
    let failed = ImportStatus::Failed {
        problem: ImportProblem::Internal,
        left: ImportLeft::Nothing,
    };
    assert_eq!(stage.import(&member, import).await?.status, failed);
    assert!(stage.texts(BLOBS).await?.is_empty());
    // One that fails for a reason says it, and only once.
    stage.upload(&member).await?;
    let job = stage.job().await?;
    let unsafe_one = stage.db.fail_import(&job, ImportProblem::Unsafe).await?;
    assert_eq!(unsafe_one, Progress::Stored);
    let again = stage.db.fail_import(&job, ImportProblem::Internal).await?;
    assert_eq!(again, Progress::Over);
    let problems = stage
        .texts("SELECT problem FROM imports ORDER BY id")
        .await?;
    assert_eq!(problems, ["internal", "unsafe"]);
    stage.end().await
}

#[tokio::test]
async fn a_report_that_nobody_acts_on_goes_after_a_week() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, owner) = (&stage.world.a.member, &stage.world.a.owner);
    let old = stage.ready(member, &[note(0, "a", None)]).await?;
    let new = stage.ready(owner, &[note(0, "a", None)]).await?;
    let age = "UPDATE imports SET ready_at = now() - CASE WHEN id = $1::uuid
                      THEN interval '169 hours' ELSE interval '167 hours' END";
    stage.test_db.run(age, &[&old.0.to_string()]).await?;
    let ImportStatus::Ready { dropped_at, .. } = stage.import(owner, new).await?.status else {
        bail!("it is not ready");
    };
    let said = "SELECT ($2::timestamptz = ready_at + interval '7 days')::text FROM imports WHERE id = $1::uuid";
    let dropped_at = serde_json::to_value(dropped_at)?;
    let dropped_at = dropped_at.as_str().context("a time")?;
    let said = stage
        .test_db
        .texts(said, &[&new.0.to_string(), dropped_at])
        .await?;
    assert_eq!(said, [Some("true".to_owned())]);
    stage.db.clean_up().await;
    let left = stage.texts("SELECT id::text FROM imports").await?;
    assert_eq!(left, [new.0.to_string()]);
    assert_eq!(stage.texts(BLOBS).await?, ["archive"]);
    assert_eq!(
        stage
            .texts("SELECT import_id::text FROM import_items")
            .await?,
        left
    );
    let scope = stage.scope(member).await?;
    let gone = stage.db.import(&scope, old).await;
    assert!(matches!(gone, Err(DbError::Refused(Refusal::NO_IMPORT))));
    stage.end().await
}
