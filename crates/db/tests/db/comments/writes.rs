//! Starting threads, answering, resolving, and changing what one has said.

use anyhow::Result;
use zettel_api::{
    ApiErrorCode, ChangedComment, CommentId, PageId, PartOf, ThreadAnchor, ThreadId, ThreadState,
    ThreadStatus, TokenScope,
};
use zettel_db::{Scope, WorkspaceSignal};
use zettel_test_support::fixtures::CommentWorld;

use super::{author, body, commented, count, page_to_view, program, shown, text_of};
use crate::support::refused_as;
use crate::tree::support::{Stage, announced, refusal, same_list};

const OPEN: ThreadState = ThreadState::Open;
const RESOLVED: ThreadState = ThreadState::Resolved;

#[tokio::test]
async fn a_thread_begins_with_a_comment_and_is_answered() -> Result<()> {
    let (stage, _) = commented().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let page = pages.extended;
    let date = "SELECT updated_at::text FROM pages WHERE id = $1::uuid";
    let date = async || stage.test_db.texts(date, &[&page.0.to_string()]).await;
    let edited = date().await?;
    let mut signals = db.signals();
    let told = [same_list(pages.extended_list, &[page])];

    let boots = body("Bring boots.")?;
    let thread = db.create_thread(&stage.guest, page, &boots).await?;
    // Whoever made the page hears of the thread, and whoever wrote in it of the answer.
    let inbox =
        |of: &zettel_test_support::fixtures::Actor| WorkspaceSignal::InboxChanged(vec![of.id]);
    assert_eq!(announced(&mut signals)?, [inbox(&a.owner), told[0].clone()]);
    assert_eq!(
        (thread.page_id, &thread.anchor),
        (page, &ThreadAnchor::Page)
    );
    assert_eq!(thread.status, ThreadStatus::Open);
    assert_eq!(
        shown(&thread),
        (Some(a.guest.id), "Bring boots.".to_owned(), 0)
    );
    assert_eq!((&thread.last, thread.first.edited_at), (&None, None));

    let map = body("And a map.")?;
    let answer = db.add_comment(&stage.member, (page, thread.id), &map);
    let answer = answer.await?;
    assert_eq!(announced(&mut signals)?, [inbox(&a.guest), told[0].clone()]);
    assert_eq!(author(&answer), Some(a.member.id));
    let whole = db
        .thread(&stage.owner, (page, thread.id), PartOf::default())
        .await?;
    assert_eq!(whole.thread.replies, 1);
    assert_eq!(whole.thread.last.as_ref(), Some(&answer));
    assert_eq!(whole.items, [thread.first, answer]);
    assert_eq!(date().await?, edited, "a comment is no edit of the page");
    stage.close().await
}

/// Every way to write, as somebody who may not.
async fn all_refused(
    stage: &Stage,
    who: &Scope,
    (page, thread, comment): (PageId, ThreadId, CommentId),
) -> Result<Vec<Option<ApiErrorCode>>> {
    let (db, at) = (&stage.db, (page, thread));
    let words = body("No.")?;
    Ok(vec![
        refused_as(db.create_thread(who, page, &body("No.")?).await),
        refused_as(db.add_comment(who, at, &words).await),
        refused_as(
            db.change_comment(who, (page, thread, comment), &words)
                .await,
        ),
        refused_as(db.set_thread_state(who, at, RESOLVED).await),
        refused_as(db.delete_comment(who, (page, thread, comment)).await),
        refused_as(db.delete_thread(who, at).await),
        refused_as(db.page_to_comment(who, page).await),
        refused_as(db.comment_body(who, (page, thread, comment)).await),
    ])
}

/// A role gives nothing: the owner of the workspace cannot open `restricted`.
#[tokio::test]
async fn it_takes_a_live_page_that_one_may_comment_on() -> Result<()> {
    let (stage, comments) = commented().await?;
    let pages = &stage.pages;
    let view = page_to_view(&stage).await?;
    let fixture = zettel_test_support::fixtures::Comments::new(&stage.test_db, &stage.world.a);
    let line = zettel_test_support::fixtures::words("Milk");
    let (listed, milk) = fixture.thread(view, &stage.world.a.guest, &line).await?;
    let reads = program(&stage, TokenScope::Read).await?;
    let confined = stage.program_for(pages.team.id).await?;
    let before = count(&stage, "SELECT count(*)::text FROM comments").await?;
    let on_extended = (pages.extended, comments.open, comments.answer);
    let secret = (pages.restricted, comments.secret, comments.secret_comment);
    for (who, at, code) in [
        (&stage.owner, secret, ApiErrorCode::NotFound),
        (&stage.admin, secret, ApiErrorCode::NotFound),
        (&stage.guest, secret, ApiErrorCode::NotFound),
        (&confined, secret, ApiErrorCode::NotFound),
        // Their own comment, on a page that they may only read.
        (&stage.guest, (view, listed, milk), ApiErrorCode::Forbidden),
        // On a page that adds people to its space such a program only reads.
        (&confined, on_extended, ApiErrorCode::Forbidden),
        (&reads, on_extended, ApiErrorCode::Forbidden),
        (
            &stage.owner,
            (pages.trashed, comments.old, comments.old_comment),
            ApiErrorCode::PageTrashed,
        ),
    ] {
        let refused = all_refused(&stage, who, at).await?;
        assert_eq!(refused, vec![Some(code); 8], "{at:?}");
    }
    let after = count(&stage, "SELECT count(*)::text FROM comments").await?;
    assert_eq!(after, before);
    stage.close().await
}

/// A thread and a comment are found on their page and in their thread, and nowhere else. Whoever asks is told
/// the same as for one that is not there.
#[tokio::test]
async fn a_thread_of_another_page_is_not_there() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let words = body("Here?")?;
    let (page, nothing) = (pages.extended, ThreadId::generate());
    for thread in [comments.secret, nothing] {
        let at = (page, thread);
        let unknown = refusal(db.add_comment(member, (page, nothing), &words).await);
        assert_eq!(unknown.map(|it| it.code), Some(ApiErrorCode::NotFound));
        assert_eq!(refusal(db.add_comment(member, at, &words).await), unknown);
        let state = db.set_thread_state(member, at, RESOLVED).await;
        assert_eq!(refusal(state), unknown);
        assert_eq!(refusal(db.delete_thread(&stage.owner, at).await), unknown);
    }
    let unknown = (page, comments.open, CommentId::generate());
    let unknown = refusal(db.delete_comment(member, unknown).await);
    assert_eq!(unknown.map(|it| it.code), Some(ApiErrorCode::NotFound));
    for comment in [comments.secret_comment, comments.resolved_comment] {
        let at = (page, comments.open, comment);
        assert_eq!(refusal(db.delete_comment(member, at).await), unknown);
        let changed = db.change_comment(member, at, &words).await;
        assert_eq!(refusal(changed), unknown);
        assert_eq!(refusal(db.comment_body(member, at).await), unknown);
    }
    stage.close().await
}

#[tokio::test]
async fn a_resolved_thread_is_answered_only_after_it_is_open_again() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (at, words) = ((page, comments.resolved), body("One more thing.")?);
    let answered = db.add_comment(&stage.member, at, &words).await;
    assert_eq!(refused_as(answered), Some(ApiErrorCode::Conflict));
    let mut signals = db.signals();
    // Anybody who may comment, also in a thread of others.
    let open = db.set_thread_state(&stage.guest, at, OPEN).await?;
    assert_eq!(open.status, ThreadStatus::Open);
    assert!(announced(&mut signals).is_ok());
    let again = db.set_thread_state(&stage.guest, at, OPEN).await?;
    assert_eq!(again, open);
    assert!(signals.try_recv().is_err(), "somebody was told of nothing");
    db.add_comment(&stage.member, at, &words).await?;

    let resolved = db.set_thread_state(&stage.guest, at, RESOLVED).await?;
    let ThreadStatus::Resolved {
        by: Some(by),
        at: when,
    } = &resolved.status
    else {
        anyhow::bail!("{resolved:?}");
    };
    assert_eq!(by.user_id, a.guest.id);
    // Whoever resolves it a second time is not the one who did.
    let again = db.set_thread_state(&stage.member, at, RESOLVED).await?;
    let ThreadStatus::Resolved {
        by: Some(still),
        at: then,
    } = &again.status
    else {
        anyhow::bail!("{again:?}");
    };
    assert_eq!((still.user_id, then), (a.guest.id, when));
    let list = db
        .threads(&stage.member, page, RESOLVED, PartOf::default())
        .await?;
    assert_eq!(list.items, [again]);
    stage.close().await
}

#[tokio::test]
async fn only_its_author_has_a_comment_say_something_else() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, page) = (&stage.db, stage.pages.extended);
    let at = (page, comments.open, comments.question);
    let words = body("Is the cabin paid?")?;
    // Full access to the page does not make it theirs.
    for other in [&stage.owner, &stage.guest] {
        let changed = db.change_comment(other, at, &words).await;
        assert_eq!(refused_as(changed), Some(ApiErrorCode::Forbidden));
        let before = db.comment_body(other, at).await;
        assert_eq!(refused_as(before), Some(ApiErrorCode::Forbidden));
    }
    let mut signals = db.signals();
    let same = body(CommentWorld::QUESTION)?;
    let before = db.comment_body(&stage.member, at).await?;
    assert_eq!(before.as_ref(), Some(&same));
    let unchanged = db.change_comment(&stage.member, at, &same).await?;
    assert_eq!(unchanged.comment.edited_at, None);
    assert_eq!(unchanged.was, unchanged.comment.said);
    assert!(signals.try_recv().is_err(), "somebody was told of nothing");

    let ChangedComment {
        comment: changed,
        was,
    } = db.change_comment(&stage.member, at, &words).await?;
    assert_eq!(was, unchanged.comment.said, "so that it can be put back");
    assert!(announced(&mut signals).is_ok());
    assert_eq!(text_of(&changed), "Is the cabin paid?");
    assert!(changed.edited_at.is_some_and(|at| at >= changed.created_at));
    let whole = db
        .thread(&stage.guest, (page, comments.open), PartOf::default())
        .await?;
    assert_eq!(whole.items[0], changed);
    assert_eq!(whole.thread.first, changed);
    // A program of the author's is the author.
    let script = program(&stage, TokenScope::Write).await?;
    let by_script = db.change_comment(&script, at, &same).await?.comment;
    assert_eq!(author(&by_script), author(&changed));
    assert_ne!(by_script.by, changed.by, "it says through what it came");
    stage.close().await
}
