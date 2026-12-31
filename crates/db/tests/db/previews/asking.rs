//! Asking for a preview.

use zettel_api::{ApiErrorCode, LinkPreviewState, PartOf};
use zettel_db::{Committed, PageSet, WorkspaceSignal};

use super::*;
use crate::support::refused_as;

const LINK: &str = "https://example.org/a";

#[tokio::test]
async fn whoever_edits_a_page_asks_and_whoever_reads_it_sees() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let refused = stage.ask(&stage.guest, page, LINK).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    let refused = stage.ask(&stage.guest, stage.pages.root, LINK).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    let refused = stage.ask(&stage.owner, stage.pages.diary, LINK).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    let refused = stage.ask(&stage.member, stage.pages.trashed, LINK).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::PageTrashed));
    assert_eq!(stage.number("SELECT count(*) FROM link_previews").await?, 0);

    let asked = stage.ask(&stage.member, page, LINK).await?;
    assert_eq!(
        (asked.state, &asked.shown),
        (LinkPreviewState::Waiting, &None)
    );
    assert_eq!(stage.seen(&stage.guest, page).await?, [asked]);
    // The same link on another page is another preview, of which nobody hears here.
    stage.ask(&stage.member, stage.pages.diary, LINK).await?;
    assert_eq!(stage.seen(&stage.owner, page).await?.len(), 1);
    stage.close().await
}

#[tokio::test]
async fn asking_while_it_waits_changes_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let mut told = stage.db.signals();
    let first = stage.ask(&stage.member, page, LINK).await?;
    let heard = told.recv().await?;
    let is_about_the_page = match &*heard {
        Committed::Workspace { signals, .. } => signals.iter().any(|signal| {
            matches!(signal, WorkspaceSignal::Pages(PageSet::Changed { page_ids, .. }) if page_ids == &[page])
        }),
        Committed::Account(_) | Committed::Resync => false,
    };
    assert!(is_about_the_page, "{heard:?}");
    let job = stage.claim().await?;
    assert_eq!(stage.ask(&stage.owner, page, LINK).await?, first);
    // Whoever asked first still stands for it, and what is fetched now is what was meant.
    stage.finish(&job, "Found", None).await?;
    let seen = stage.seen(&stage.member, page).await?;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].state, LinkPreviewState::Ready);

    // After that it is a new one with the old id, and the old one is shown meanwhile.
    let again = stage.ask(&stage.owner, page, LINK).await?;
    assert_eq!(
        (again.id, again.state),
        (first.id, LinkPreviewState::Waiting)
    );
    assert_eq!(again.shown, seen[0].shown);
    // What comes late for the first time that it was asked for is not taken.
    stage.finish(&job, "Late", None).await?;
    assert_eq!(stage.seen(&stage.member, page).await?, [again]);
    stage.close().await
}

#[tokio::test]
async fn there_is_an_end_to_how_many_wait_and_how_many_a_page_has() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    for number in 0..20 {
        stage
            .ask(&stage.member, page, &format!("{LINK}/{number}"))
            .await?;
    }
    let more = href(LINK);
    let refused = stage.db.ask_for_preview(&stage.member, page, &more).await?;
    assert_eq!(refused, AskedPreview::TooMany);
    // One that waits already is no other one.
    stage.ask(&stage.member, page, &format!("{LINK}/0")).await?;
    stage.ask(&stage.owner, page, LINK).await?;

    let fill = "INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state)
                SELECT $1::uuid, uuidv7(), $2::uuid, 'https://example.org/' || n, sha256(n::text::bytea), $3
                  FROM generate_series(1, $4::int) AS n";
    let (workspace, root) = (stage.world.a.id.0.to_string(), page.0.to_string());
    stage
        .test_db
        .run(fill, &[&workspace, &root, "failed", "479"])
        .await?;
    let refused = stage
        .ask(&stage.owner, page, "https://example.org/new")
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    // One that is there can be fetched again.
    stage
        .test_db
        .run("UPDATE link_previews SET state = 'failed'", &[])
        .await?;
    stage.ask(&stage.owner, page, LINK).await?;

    let closed = stage.pages.child.0.to_string();
    stage
        .test_db
        .run(fill, &[&workspace, &closed, "waiting", "199"])
        .await?;
    let refused = stage
        .ask(&stage.member, page, "https://example.org/x")
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    let refused = stage
        .db
        .ask_for_preview(&stage.member, stage.pages.diary, &more);
    assert_eq!(refused.await?, AskedPreview::TooMany);
    stage.close().await
}

#[tokio::test]
async fn a_long_list_comes_in_parts() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let fill = "INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state)
                SELECT $1::uuid, uuidv7(), $2::uuid, 'https://example.org/' || n, sha256(n::text::bytea), 'failed'
                  FROM generate_series(1, 101) AS n";
    let (workspace, root) = (stage.world.a.id.0.to_string(), page.0.to_string());
    stage.test_db.run(fill, &[&workspace, &root]).await?;
    let access = stage
        .db
        .page_access(&stage.member, page, AccessLevel::View)
        .await?;
    let first = stage.db.page_previews(&access, PartOf::default()).await?;
    assert_eq!(first.items.len(), 100);
    let next = first.next.context("no next part")?;
    let second = stage
        .db
        .page_previews(&access, PartOf::behind(Some(next)))
        .await?;
    assert_eq!((second.items.len(), second.next), (1, None));
    assert_ne!(second.items[0].id, next);
    stage.close().await
}
