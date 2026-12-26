//! Files that are put on another page as well.

use anyhow::Result;
use zettel_api::{AccessLevel, ApiErrorCode, CopiedFile, FileId, PageId, TokenScope};
use zettel_db::{DbError, Refusal, Scope};

use super::support::{Stage, content, read};
use crate::support::{program, refusal, refused_as, token_scope};

async fn copy(
    stage: &Stage,
    who: &Scope,
    from: PageId,
    files: &[FileId],
    to: PageId,
) -> Result<Vec<CopiedFile>, DbError> {
    let from = stage.db.page_access(who, from, AccessLevel::View).await?;
    stage.db.copy_files(&from, files, to).await
}

async fn count(stage: &Stage) -> Result<Vec<Option<String>>> {
    stage
        .test_db
        .texts("SELECT count(*)::text FROM files", &[])
        .await
}

#[tokio::test]
async fn a_copy_shares_the_bytes_and_takes_no_room() -> Result<()> {
    let stage = Stage::new().await?;
    let (from, to) = (stage.pages.extended, stage.pages.diary);
    let sent = content(1000);
    let first = stage.send(&stage.admin, from, &sent).await?;
    // Whoever copies did not send it, and there is no room at all.
    stage.leave_room(0).await?;
    let asked = [first.id, stage.bodies.file];
    let copies = copy(&stage, &stage.member, from, &asked, to).await?;
    let named: Vec<_> = copies
        .iter()
        .map(|copy| (copy.from, copy.file.name.as_str(), copy.file.size_bytes))
        .collect();
    let report = stage.bodies.file_content.len().try_into()?;
    assert_eq!(
        named,
        [
            (first.id, "file", 1000),
            (stage.bodies.file, "report.pdf", report)
        ]
    );
    assert_eq!(stage.blobs("ready").await?, 2);
    // Refused if there was more than before.
    stage.begin(&stage.member, to, 0).await?;
    let page = stage
        .db
        .page_access(&stage.member, to, AccessLevel::View)
        .await?;
    let listed = stage.db.page_files(&page).await?;
    let copied: Vec<_> = copies.into_iter().map(|copy| copy.file).collect();
    assert_eq!(listed, copied);
    // It stays when the original goes, and nothing more counts than before.
    for page in [from, stage.pages.root] {
        stage.db.trash_page(&stage.owner, page).await?;
        stage.db.delete_page(&stage.owner, page).await?;
    }
    let served = stage.db.file_on_page(&page, listed[0].id).await?;
    assert!(read(&served.blob, 0..1000).await? == sent);
    assert_eq!(
        refused_as(stage.begin(&stage.member, to, 1).await),
        Some(ApiErrorCode::QuotaExceeded)
    );
    stage.begin(&stage.member, to, 0).await?;
    stage.close().await
}

#[tokio::test]
async fn it_takes_the_right_to_read_the_one_page_and_to_edit_the_other() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let file = [stage.bodies.file];
    let private = [stage.send(&stage.member, pages.diary, b"private").await?.id];
    let before = count(&stage).await?;
    for (who, from, files, to, refused) in [
        // Reads the source, and may not write.
        (
            &stage.guest,
            pages.extended,
            &file,
            pages.extended,
            Refusal::LEVEL_TOO_LOW,
        ),
        // Does not know where it should go.
        (
            &stage.owner,
            pages.extended,
            &file,
            pages.diary,
            Refusal::NO_PAGE,
        ),
        (
            &stage.member,
            pages.extended,
            &file,
            pages.trashed,
            Refusal::PAGE_TRASHED,
        ),
        // Cannot read the source, whatever they know about it.
        (
            &stage.owner,
            pages.diary,
            &private,
            pages.root,
            Refusal::NO_PAGE,
        ),
        // Claims that it is on a page that they can read.
        (
            &stage.owner,
            pages.extended,
            &private,
            pages.root,
            Refusal::NO_FILE,
        ),
        // Reads both pages, and asks the wrong one.
        (
            &stage.member,
            pages.root,
            &private,
            pages.root,
            Refusal::NO_FILE,
        ),
    ] {
        assert_eq!(refusal(copy(&stage, who, from, files, to).await)?, refused);
    }
    // One that is missing keeps all the others.
    let some = [stage.bodies.file, FileId::generate()];
    let refused = copy(&stage, &stage.member, pages.extended, &some, pages.root).await;
    assert_eq!(refusal(refused)?, Refusal::NO_FILE);
    assert_eq!(count(&stage).await?, before);
    stage.close().await
}

/// The access to the source was looked at before the lock.
#[tokio::test]
async fn whoever_lost_the_source_meanwhile_gets_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let file = stage.send(&stage.admin, pages.shared, b"minutes").await?.id;
    let from = stage
        .db
        .page_access(&stage.member, pages.shared, AccessLevel::View)
        .await?;
    let revoke = "DELETE FROM access_grants WHERE access_list_id = $1::uuid AND user_id = $2::uuid";
    let (list, member) = (
        pages.shared_list.0.to_string(),
        stage.member.user_id().0.to_string(),
    );
    assert_eq!(stage.test_db.run(revoke, &[&list, &member]).await?, 1);
    let refused = stage.db.copy_files(&from, &[file], pages.root).await;
    assert_eq!(refusal(refused)?, Refusal::NO_PAGE);
    stage.close().await
}

/// A copy shows the file to whoever reads the other page, which is sharing.
#[tokio::test]
async fn a_program_that_may_not_share_copies_where_everybody_can_read_the_source() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, a) = (&stage.pages, &stage.world.a);
    let file = [stage.send(&stage.member, pages.root, b"x").await?.id];
    for (scope, allowed) in [(TokenScope::Write, false), (TokenScope::Full, true)] {
        let program = token_scope(&stage.test_db, &stage.db, a, &a.member, scope).await?;
        copy(&stage, &program, pages.root, &file, pages.child).await?;
        // The guest reads the source as well, and all others read both.
        copy(
            &stage,
            &program,
            pages.extended,
            &[stage.bodies.file],
            pages.child,
        )
        .await?;
        let elsewhere = copy(&stage, &program, pages.root, &file, pages.extended).await;
        if allowed {
            elsewhere?;
        } else {
            assert_eq!(refusal(elsewhere)?, Refusal::TOKEN_TOO_WEAK);
        }
    }
    stage.close().await
}

#[tokio::test]
async fn a_program_for_one_space_brings_nothing_in_from_outside() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, a) = (&stage.pages, &stage.world.a);
    let private = [stage.send(&stage.member, pages.diary, b"private").await?.id];
    let secret = a
        .space_token(&stage.test_db, &a.member, TokenScope::Write, pages.team.id)
        .await?;
    let program = program(&stage.db, a, secret).await?;
    let refused = copy(&stage, &program, pages.diary, &private, pages.root).await;
    assert_eq!(refusal(refused)?, Refusal::NO_PAGE);
    let file = [stage.send(&program, pages.root, b"inside").await?.id];
    let refused = copy(&stage, &program, pages.root, &file, pages.diary).await;
    assert_eq!(refusal(refused)?, Refusal::NO_PAGE);
    copy(&stage, &program, pages.root, &file, pages.child).await?;
    stage.close().await
}
