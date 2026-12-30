//! An upload or a copy that is asked for twice with one key.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiErrorCode, ChangeKey, Made, PageId};
use zettel_db::body::TextChange;
use zettel_db::{DoneAlready, NamedChange, Principal, Scope};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, content};
use crate::approver::Always;
use crate::support::{became, begun, principal, refused_as};

const ONCE: Option<ApiErrorCode> = Some(ApiErrorCode::AlreadyDone);

/// Somebody who names what they ask for, and where they do.
async fn asks(stage: &Stage, who: &Actor) -> Result<(Principal, Scope)> {
    let change = NamedChange::new(ChangeKey::generate(), "POST", "/files?name=file", b"1000");
    let caller = principal(&stage.db, who).await?.naming(Some(change));
    let scope = stage.db.enter(&caller, stage.world.a.id).await?;
    Ok((caller, scope))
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

/// The change of the text comes after the approval, and a crash can lose it.
#[tokio::test]
async fn an_approval_uses_no_key_up() -> Result<()> {
    let stage = Stage::new().await?;
    let (caller, member) = asks(&stage, &stage.world.a.member).await?;
    let approver = Always::new(true);
    let member = member.asking(approver.clone());
    let page = stage.db.text_to_change(&member, stage.pages.child).await?;
    stage.db.agree_to_text(&page, TextChange::Append).await?;
    approver.asked().pop().context("nobody was asked")?;
    assert_eq!(stage.db.done_already(&caller).await?, None);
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
    stage.send(&program, page, &content(1000)).await?;
    assert_eq!(became(&stage.test_db).await?, "done");
    stage.close().await
}
