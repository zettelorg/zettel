//! Files that come before their page, and are there with it or not at all.

use anyhow::Result;
use zettel_api::{
    AccessLevel, ApiErrorCode, NewPlace, Page, PageDraft, PageId, PageTitle, ParentRef, PartOf,
};
use zettel_db::body::{FirstBody, PageContent, Started, start};
use zettel_db::files::{Announced, WaitsForPage};
use zettel_db::tree::FirstText;
use zettel_db::{DbError, NamedChange, Refusal, StepNumber};
use zettel_doc::blocks::seed;
use zettel_doc::markdown::file_block;

use super::support::{MIB, Stage, content, name, put, stored};
use crate::support::{eventually, refusal, refused_as};

const STEP: i64 = MIB / 16;

/// A file of which nobody has said how large it is, as one that is fetched.
async fn arrives(stage: &Stage, db: &zettel_db::Db, content: &[u8]) -> Result<WaitsForPage> {
    let file = db.begin_ahead(&stage.member, name("file")?, Announced::Unknown);
    let file = file.await?;
    file.make_room(content.len() as u64).await?;
    put(file.blob(), content).await?;
    Ok(db.finish_ahead(file, stored(content)).await?)
}

/// Makes a page that shows these files.
async fn make(
    stage: &Stage,
    started: &Started,
    place: NewPlace,
    files: &[WaitsForPage],
) -> Result<Page, DbError> {
    let blocks: Vec<_> = files.iter().map(|it| file_block(it.file())).collect();
    let snapshot = seed(&blocks).map_err(|error| DbError::Internal(error.into()))?;
    let body = FirstBody::new(snapshot, &PageContent::new(blocks))?;
    let title = PageTitle::try_from("Trip".to_owned());
    let new = PageDraft {
        place,
        title: title.map_err(|error| DbError::Internal(error.into()))?,
        icon: None,
        tags: Vec::new(),
    };
    let files: Vec<_> = files.iter().collect();
    let text = FirstText {
        writer: &started.writer,
        body: &body,
        files: &files,
    };
    let made = started.db.create_page_with(&stage.member, &new, Some(text));
    Ok(made.await?.page)
}

fn below(page_id: PageId) -> NewPlace {
    NewPlace::last_in(ParentRef::Page { page_id })
}

#[tokio::test]
async fn a_page_has_the_files_that_came_before_it() -> Result<()> {
    let stage = Stage::new().await?;
    let started = start(&stage.test_db.url()).await?;
    let (before, _) = stage.room_taken().await?;
    let mut files = Vec::new();
    // Two of them are the same bytes.
    for size in [5, 100_000, 5] {
        files.push(arrives(&stage, &started.db, &content(size)).await?);
    }
    // They are on no page.
    let named = "SELECT id::text FROM files WHERE name = 'file'";
    assert!(stage.test_db.texts(named, &[]).await?.is_empty());
    let page = make(&stage, &started, below(stage.pages.root), &files).await?;
    let access = started
        .db
        .page_access(&stage.member, page.id, AccessLevel::View);
    let list = started
        .db
        .page_files(&access.await?, PartOf::default())
        .await?;
    let list: Vec<_> = list.items.iter().map(|file| file.id).collect();
    let mut sent: Vec<_> = files.iter().map(|it| it.file().id).collect();
    sent.sort_unstable();
    assert_eq!(list, sent);
    // Each counts what it is, and nothing that was taken for it on the way.
    let after = before + STEP + 2 * STEP + STEP;
    assert_eq!(stage.room_taken().await?, (after, after));
    drop(files);
    // What is dropped now has become a file, and stays.
    let read =
        "SELECT count(*)::text FROM files f JOIN blobs b ON b.id = f.blob_id AND b.state = 'ready'
                 WHERE f.page_id = $1::uuid";
    let page = page.id.0.to_string();
    let there = stage.test_db.texts(read, &[&page]).await?;
    assert_eq!(there, [Some("3".to_owned())]);
    started.db.close().await;
    stage.close().await
}

/// Each is a step before the text of the page is written. The next request finds it by its name, and one that is here at the same
/// time hears that it is not known yet what becomes of the text, whose file has another id than its own.
#[tokio::test]
async fn a_file_goes_on_a_page_that_is_there_as_a_step() -> Result<()> {
    let stage = Stage::new().await?;
    let db = &stage.db;
    let change = NamedChange::generate();
    let page = db.text_to_change(&stage.member, stage.pages.root).await?;
    let page = page.naming(change);
    let step = change.step(StepNumber(0));
    assert_eq!(db.stored_as_step(&page, step).await?, None);
    let files = [
        arrives(&stage, db, b"one").await?,
        arrives(&stage, db, b"one").await?,
    ];
    db.put_as_step(&page, Some(step), &files[0]).await?;
    let second = db.put_as_step(&page, Some(step), &files[1]).await;
    assert!(matches!(second, Err(DbError::OutcomeUnknown(_))));
    let stored = db.stored_as_step(&page, step).await?;
    assert_eq!(stored.as_ref(), Some(files[0].file()));
    // The change itself is still to come.
    db.is_new_edit(page.scope()).await?;
    drop(files);
    eventually(async || Ok(stage.blobs("uploading").await? == 0)).await?;
    assert_eq!(db.stored_as_step(&page, step).await?, stored);
    stage.close().await
}

/// Nothing of a page that is not made is left, and the room is there again.
#[tokio::test]
async fn files_without_their_page_go() -> Result<()> {
    let stage = Stage::new().await?;
    let started = start(&stage.test_db.url()).await?;
    let before = stage.room_taken().await?;
    let files = [arrives(&stage, &started.db, &content(100_000)).await?];
    assert_ne!(stage.room_taken().await?, before);
    let refused = make(&stage, &started, below(stage.pages.trashed), &files).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::PageTrashed));
    drop(files);
    eventually(async || Ok(stage.room_taken().await? == before)).await?;
    assert_eq!(stage.blobs("uploading").await?, 0);

    // Room is asked for once more with the page: an admin may have taken it away since.
    let files = [arrives(&stage, &started.db, &content(100_000)).await?];
    stage.leave_room(-STEP).await?;
    let full = make(&stage, &started, below(stage.pages.root), &files).await;
    assert_eq!(refusal(full)?, Refusal::NO_ROOM);
    started.db.close().await;
    stage.close().await
}
