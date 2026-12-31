//! An upload or a copy that is asked for twice with one key.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiErrorCode, ChangeKey, Made, PageId};
use zettel_db::{DoneAlready, NamedChange, Principal, Scope, StepName, StepNumber};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, content, put, stored};
use crate::support::{became, begun, principal, refused_as};

const ONCE: Option<ApiErrorCode> = Some(ApiErrorCode::AlreadyDone);

/// Somebody who names what they ask for, and where they do.
async fn asks(stage: &Stage, who: &Actor) -> Result<(Principal, Scope)> {
    let change = NamedChange::new(ChangeKey::generate(), "POST", "/files?name=file", b"1000");
    let caller = principal(&stage.db, who).await?.naming(Some(change));
    let scope = stage.db.enter(&caller, stage.world.a.id).await?;
    Ok((caller, scope))
}

/// What a step before the change of this request goes by.
fn step_of(scope: &Scope, number: u8) -> Result<StepName> {
    let change = scope.change().context("it has a name")?;
    Ok(change.step(StepNumber(number)))
}

async fn files_on(stage: &Stage, page: PageId) -> Result<usize> {
    let files = "SELECT id::text FROM files WHERE page_id = $1::uuid";
    let page = page.0.to_string();
    Ok(stage.test_db.texts(files, &[&page]).await?.len())
}

/// Taking room for it is not the upload: one that breaks off then leaves the key free.
#[tokio::test]
async fn a_file_is_stored_once_and_the_bytes_of_the_second_go() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let before = files_on(&stage, page).await?;
    let (caller, member) = asks(&stage, &stage.world.a.member).await?;
    let broken = stage.begin(&member, page, 1000).await?;
    assert_eq!(stage.db.done_already(&caller).await?, None);
    drop(broken);

    let sent = content(1000);
    let file_id = stage.send(&member, page, &sent).await?.id;
    assert_eq!(refused_as(stage.send(&member, page, &sent).await), ONCE);
    assert_eq!(files_on(&stage, page).await?, before + 1);
    let made = Some(Made::File { file_id });
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made }));
    // What the other two had taken is given back.
    crate::support::eventually(async || Ok(stage.blobs("uploading").await? == 0)).await?;
    stage.close().await
}

#[tokio::test]
async fn files_are_copied_once_and_it_is_said_where_they_are() -> Result<()> {
    let stage = Stage::new().await?;
    let (from, to) = (stage.pages.extended, stage.pages.child);
    let (caller, member) = asks(&stage, &stage.world.a.member).await?;
    let before = files_on(&stage, to).await?;
    let source = stage.db.page_access(&member, from, AccessLevel::View);
    let source = source.await?;
    let files = [stage.bodies.file];
    stage.db.copy_files(&source, &files, to).await?;
    let again = stage.db.copy_files(&source, &files, to).await;
    assert_eq!(refused_as(again), ONCE);
    assert_eq!(files_on(&stage, to).await?, before + 1);
    let copied = u32::try_from(files.len())?;
    let made = Some(Made::Files {
        page_id: to,
        copied,
    });
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made }));
    // Whoever cannot open that page any more does not hear of it.
    stage.db.trash_page(&stage.owner, to).await?;
    assert_eq!(stage.db.done_already(&caller).await?, told);
    stage.test_db.run("DELETE FROM access_grants", &[]).await?;
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made: None }));
    stage.close().await
}

/// A file that its page is to show is stored before the change that shows it. So it says nothing about the change, and
/// the same request finds it again, whatever became of the rest.
#[tokio::test]
async fn a_file_before_a_change_is_stored_once_and_is_not_the_change() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let before = files_on(&stage, page).await?;
    let (caller, member) = asks(&stage, &stage.world.a.member).await?;
    let access = stage
        .db
        .page_access(&member, page, AccessLevel::Edit)
        .await?;
    let steps = [step_of(&member, 0)?, step_of(&member, 1)?];
    let send = async |step: StepName, sent: &[u8]| {
        let upload = stage.begin(&member, page, sent.len() as u64).await?;
        put(upload.blob(), sent).await?;
        let upload = upload.before_the_change(Some(step));
        stage.db.finish_upload(upload, stored(sent)).await
    };
    let mut files = Vec::new();
    for step in steps {
        assert_eq!(stage.db.stored_as_step(&access, step).await?, None);
        let file = send(step, &content(1000)).await?;
        // Whoever was slower gets the one that is there.
        assert_eq!(send(step, &content(1000)).await?, file);
        assert_eq!(
            stage.db.stored_as_step(&access, step).await?.as_ref(),
            Some(&file)
        );
        files.push(file.id);
    }
    assert_ne!(files[0], files[1]);
    assert_eq!(files_on(&stage, page).await?, before + 2);
    assert_eq!(stage.db.done_already(&caller).await?, None);

    // Neither another change of the same person nor the same page by somebody else finds it.
    for who in [&stage.world.a.member, &stage.world.a.owner] {
        let (_, other) = asks(&stage, who).await?;
        let step = step_of(&other, 0)?;
        let other = stage
            .db
            .page_access(&other, page, AccessLevel::Edit)
            .await?;
        assert_eq!(stage.db.stored_as_step(&other, step).await?, None);
    }
    // The change itself has its name still.
    let last = stage.send(&member, page, b"the change").await?;
    let made = Some(Made::File { file_id: last.id });
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made }));
    stage.close().await
}

/// Two requests for the same file that the server fetches are one fetch, which has the name of the first. Each of them has
/// its own name all the same.
#[tokio::test]
async fn a_request_that_waited_for_the_file_of_another_is_done_as_well() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let member = &stage.world.a.member;
    let (first, second) = (asks(&stage, member).await?, asks(&stage, member).await?);
    let file_id = stage.send(&first.1, page, &content(1000)).await?.id;
    let before = files_on(&stage, page).await?;
    let access = async |scope: &Scope| {
        let access = stage.db.page_access(scope, page, AccessLevel::Edit);
        access.await
    };
    let waited = access(&second.1).await?;
    assert_eq!(stage.db.stored_as_the_change(&waited).await?, None);
    // Whoever goes on in the name of the first finds what that has stored.
    let name = first.1.change().context("it has a name")?;
    let found = stage
        .db
        .stored_as_the_change(&waited.clone().naming(name))
        .await?;
    assert_eq!(found.map(|file| file.id), Some(file_id));
    stage.db.made_as_well(&waited, file_id).await?;
    let made = Some(Made::File { file_id });
    for (caller, scope) in [&first, &second] {
        let told = stage.db.done_already(caller).await?;
        assert_eq!(told, Some(DoneAlready { made }));
        let again = stage.db.made_as_well(&access(scope).await?, file_id).await;
        assert_eq!(refused_as(again), ONCE);
    }
    assert_eq!(files_on(&stage, page).await?, before);
    stage.close().await
}

/// Somebody may send nothing more after that, so the line about the upload says nothing yet.
#[tokio::test]
async fn taking_room_for_a_file_is_not_said_to_be_the_upload() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, a) = (stage.pages.child, &stage.world.a);
    let of = (a, &a.member);
    let program = begun(&stage.test_db, &stage.db, of, "upload_file").await?;
    let broken = stage.begin(&program, page, 1000).await?;
    assert_eq!(became(&stage.test_db).await?, "open");
    drop(broken);
    // Nor is a file that is stored before the change that shows it.
    let step = stage.begin(&program, page, 3).await?;
    put(step.blob(), b"one").await?;
    let step = step.before_the_change(None);
    stage.db.finish_upload(step, stored(b"one")).await?;
    assert_eq!(became(&stage.test_db).await?, "open");
    stage.send(&program, page, &content(1000)).await?;
    assert_eq!(became(&stage.test_db).await?, "done");
    stage.close().await
}
