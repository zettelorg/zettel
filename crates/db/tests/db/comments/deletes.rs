//! Deleting comments and threads, and that no thread is ever left without a comment.

use anyhow::Result;
use zettel_api::{ApiErrorCode, AuditAction, CommentId, PartOf, ThreadState, TokenScope};
use zettel_test_support::fixtures::{Comments, words};

use super::{commented, count, empty_threads, program};
use crate::support::refused_as;
use crate::tree::support::{Stage, announced};

/// The actions of the lines that the log of the workspace has about comments, oldest first.
async fn logged(stage: &Stage) -> Result<Vec<Option<String>>> {
    let lines = "SELECT action FROM audit_log WHERE action IN ('comment_removed', 'thread_removed')
                  ORDER BY id";
    stage.test_db.texts(lines, &[]).await
}

#[tokio::test]
async fn people_delete_their_own_comments_and_full_access_those_of_anybody() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, page) = (&stage.db, stage.pages.extended);
    let question = (page, comments.open, comments.question);
    let answer = (page, comments.open, comments.answer);
    // The member may edit the page, and the guest comment on it.
    let script = program(&stage, TokenScope::Write).await?;
    for (other, theirs) in [
        (&stage.guest, question),
        (&stage.member, answer),
        (&stage.admin, answer),
        (&script, answer),
    ] {
        let deleted = db.delete_comment(other, theirs).await;
        assert_eq!(refused_as(deleted), Some(ApiErrorCode::Forbidden));
    }
    assert_eq!(logged(&stage).await?, []);
    let mut signals = db.signals();
    let _ = db.delete_comment(&stage.guest, answer).await?;
    assert!(announced(&mut signals).is_ok());
    assert_eq!(logged(&stage).await?, [], "their own is nobody's business");
    let left = db
        .thread(&stage.member, (page, comments.open), PartOf::default())
        .await?;
    assert_eq!((left.thread.replies, left.items.len()), (0, 1));

    // The owner has full access, and it is written down who took away the words of another.
    let _ = db.delete_comment(&stage.owner, question).await?;
    let removed = AuditAction::CommentRemoved.as_str().to_owned();
    assert_eq!(logged(&stage).await?, [Some(removed)]);
    let gone = db
        .thread(&stage.member, (page, comments.open), PartOf::default())
        .await;
    assert_eq!(
        refused_as(gone),
        Some(ApiErrorCode::NotFound),
        "with its last comment"
    );
    let again = db.delete_comment(&stage.owner, question).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    stage.close().await
}

/// Invariant 2: a thread has at least one comment. Whatever the order in which its comments go, it is there
/// with those that are left, and gone with the last.
#[tokio::test]
async fn a_thread_has_a_comment_until_it_goes_with_its_last_one() -> Result<()> {
    let (stage, _) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let fixture = Comments::new(&stage.test_db, a);
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        let (thread, first) = fixture.thread(page, &a.member, &words("One")).await?;
        let mut all: Vec<CommentId> = vec![first];
        for text in ["Two", "Three"] {
            let line = words(text);
            all.push(fixture.answer((page, thread), &a.member, &line).await?);
        }
        for (done, nth) in order.into_iter().enumerate() {
            let whole = db
                .thread(&stage.guest, (page, thread), PartOf::default())
                .await?;
            assert_eq!(whole.items.len(), 3 - done, "{order:?}");
            assert_eq!(whole.thread.first, whole.items[0]);
            let _ = db
                .delete_comment(&stage.member, (page, thread, all[nth]))
                .await?;
            assert_eq!(empty_threads(&stage).await?, 0, "{order:?}");
        }
        let gone = db
            .thread(&stage.guest, (page, thread), PartOf::default())
            .await;
        assert_eq!(refused_as(gone), Some(ApiErrorCode::NotFound), "{order:?}");
    }
    // Two people take the last two at the same moment.
    for _ in 0..10 {
        let (thread, first) = fixture.thread(page, &a.member, &words("One")).await?;
        let two = words("Two");
        let second = fixture.answer((page, thread), &a.guest, &two).await?;
        let (one, other) = tokio::join!(
            db.delete_comment(&stage.member, (page, thread, first)),
            db.delete_comment(&stage.guest, (page, thread, second)),
        );
        let _ = one?;
        let _ = other?;
        assert_eq!(empty_threads(&stage).await?, 0);
        let left = "SELECT count(*)::text FROM comment_threads";
        assert_eq!(count(&stage, left).await?, 4, "those of the beginning");
    }
    stage.close().await
}

#[tokio::test]
async fn full_access_deletes_a_thread_with_all_that_was_said_in_it() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, page) = (&stage.db, stage.pages.extended);
    let at = (page, comments.open);
    let full = program(&stage, TokenScope::Full).await?;
    // The member wrote its first comment, and may edit the page.
    for other in [&stage.member, &stage.guest, &stage.admin, &full] {
        let deleted = db.delete_thread(other, at).await;
        assert_eq!(refused_as(deleted), Some(ApiErrorCode::Forbidden));
    }
    let mut signals = db.signals();
    let _ = db.delete_thread(&stage.owner, at).await?;
    assert!(announced(&mut signals).is_ok());
    let removed = AuditAction::ThreadRemoved.as_str().to_owned();
    assert_eq!(logged(&stage).await?, [Some(removed)]);
    let left = "SELECT count(*)::text FROM comments WHERE page_id =
                  (SELECT id FROM pages WHERE title = 'Notes for Gus')";
    assert_eq!(count(&stage, left).await?, 1, "that of the other thread");
    let again = db.delete_thread(&stage.owner, at).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    let open = ThreadState::Open;
    let list = db
        .threads(&stage.guest, page, open, PartOf::default())
        .await?;
    assert_eq!(list.items, []);
    stage.close().await
}
