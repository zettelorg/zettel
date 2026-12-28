//! Who reads the threads of a page, and what they are told in them.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, CommentAuthor, EditedThrough, Inline, PageId, ThreadAnchor, ThreadId,
    ThreadState, ThreadStatus, TokenScope,
};
use zettel_db::Scope;
use zettel_test_support::fixtures::{CommentWorld, Comments, words};

use super::{author, body, commented, page_to_view, program, shown, text_of};
use crate::support::refused_as;
use crate::tree::support::{Stage, refusal};

const OPEN: ThreadState = ThreadState::Open;

#[tokio::test]
async fn whoever_opens_a_page_reads_its_threads() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let view = page_to_view(&stage).await?;
    Comments::new(&stage.test_db, a)
        .thread(view, &a.owner, &words("Milk"))
        .await?;
    for reader in [&stage.owner, &stage.admin, &stage.member, &stage.guest] {
        let open = db.threads(reader, page, OPEN, None).await?;
        assert_eq!(open.next, None);
        let [thread] = open.threads.as_slice() else {
            anyhow::bail!("{open:?}");
        };
        assert_eq!((thread.id, thread.page_id), (comments.open, page));
        assert_eq!(thread.anchor, ThreadAnchor::Page);
        assert_eq!(thread.status, ThreadStatus::Open);
        let question = (Some(a.member.id), CommentWorld::QUESTION.to_owned(), 1);
        assert_eq!(shown(thread), question);
        let last = thread.last.as_ref().context("no last comment")?;
        assert_eq!((last.id, author(last)), (comments.answer, Some(a.guest.id)));
        assert_eq!(text_of(&last.text), CommentWorld::ANSWER);
        let named: Vec<_> = open
            .named
            .people
            .iter()
            .map(|person| person.user_id)
            .collect();
        let mut both = vec![a.member.id, a.guest.id];
        both.sort();
        assert_eq!(named, both);
        assert_eq!(open.named.pages, []);

        let whole = db.thread(reader, page, comments.open).await?;
        assert_eq!(&whole.thread, thread);
        let ids: Vec<_> = whole.comments.iter().map(|comment| comment.id).collect();
        assert_eq!(ids, [comments.question, comments.answer]);
        assert_eq!(whole.named, open.named);
        // With no more than `view`.
        assert_eq!(db.threads(reader, view, OPEN, None).await?.threads.len(), 1);
    }
    stage.close().await
}

/// The owner wrote it about a page that only the member opens.
#[tokio::test]
async fn a_resolved_thread_says_who_resolved_it_and_names_only_what_its_reader_may_know()
-> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    for (reader, opens_the_link) in [
        (&stage.member, true),
        (&stage.owner, false),
        (&stage.guest, false),
    ] {
        let resolved = ThreadState::Resolved;
        let list = db.threads(reader, pages.extended, resolved, None).await?;
        let [thread] = list.threads.as_slice() else {
            anyhow::bail!("{list:?}");
        };
        assert_eq!(thread.id, comments.resolved);
        let ThreadStatus::Resolved { by: Some(by), .. } = &thread.status else {
            anyhow::bail!("{thread:?}");
        };
        assert_eq!(by.user_id, a.member.id);
        assert_eq!(thread.last, None);
        let line = thread.first.text.as_slice();
        // The ids are the words of whoever wrote them, and everybody who reads the comment reads those.
        assert!(line.contains(&Inline::PageLink {
            page_id: pages.restricted
        }));
        let linked: Vec<PageId> = list.named.pages.iter().map(|page| page.page_id).collect();
        let expected = if opens_the_link {
            vec![pages.restricted]
        } else {
            Vec::new()
        };
        assert_eq!(linked, expected);
        let whole = db.thread(reader, pages.extended, comments.resolved).await?;
        assert_eq!(whole.named, list.named);
        let people = list.named.people.len();
        assert_eq!(people, 3, "the owner, the member and the guest");
    }
    stage.close().await
}

/// What somebody gets who asks for the threads of a page, and for one of them.
async fn asked(
    stage: &Stage,
    reader: &Scope,
    page: PageId,
    thread: ThreadId,
) -> (Option<ApiErrorCode>, Option<ApiErrorCode>) {
    let list = stage.db.threads(reader, page, OPEN, None).await;
    let one = stage.db.thread(reader, page, thread).await;
    (refused_as(list), refused_as(one))
}

/// A role gives nothing here: the owner and the admin of the workspace cannot open `restricted`.
#[tokio::test]
async fn whoever_cannot_open_a_page_learns_nothing_of_its_threads() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let elsewhere = crate::support::scope(db, &stage.world.b.owner, stage.world.b.id).await?;
    let confined = stage.program_for(pages.team.id).await?;
    let not_found = Some(ApiErrorCode::NotFound);
    let nowhere = PageId::generate();
    for reader in [
        &stage.owner,
        &stage.admin,
        &stage.guest,
        &elsewhere,
        &confined,
    ] {
        let hidden = asked(&stage, reader, pages.restricted, comments.secret).await;
        assert_eq!(hidden, (not_found, not_found));
        // As for a page that is not there, and for a thread that is not.
        let unknown = db.thread(reader, nowhere, comments.secret).await;
        let hidden = db.thread(reader, pages.restricted, comments.secret).await;
        assert_eq!(refusal(hidden), refusal(unknown));
    }
    let member = &stage.member;
    let secret = db.thread(member, pages.restricted, comments.secret).await?;
    assert_eq!(text_of(&secret.comments[0].text), CommentWorld::SECRET);
    // A thread is on its page and on no other.
    let moved = db.thread(member, pages.extended, comments.secret).await;
    let none = db.thread(member, pages.extended, ThreadId::generate());
    assert_eq!(refused_as(moved), not_found);
    assert_eq!(refused_as(none.await), not_found);
    // The program reads the page that adds people to its space, and the member's read token everything of theirs.
    let reads = program(&stage, TokenScope::Read).await?;
    for (reader, page, thread) in [
        (&confined, pages.extended, comments.open),
        (&reads, pages.restricted, comments.secret),
    ] {
        assert_eq!(asked(&stage, reader, page, thread).await, (None, None));
    }
    stage.close().await
}

#[tokio::test]
async fn the_threads_of_a_page_in_the_trash_are_read_with_it() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, trashed) = (&stage.db, stage.pages.trashed);
    let list = db.threads(&stage.member, trashed, OPEN, None).await?;
    assert_eq!(list.threads.len(), 1);
    let old = db.thread(&stage.member, trashed, comments.old).await?;
    assert_eq!(text_of(&old.comments[0].text), CommentWorld::OLD);
    stage.close().await
}

#[tokio::test]
async fn a_list_goes_on_after_its_fiftieth_thread() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let fixture = Comments::new(&stage.test_db, a);
    let mut all = vec![comments.open];
    for number in 0..50 {
        let line = words(&format!("Thread {number}"));
        all.push(fixture.thread(page, &a.member, &line).await?.0);
    }
    let first = db.threads(&stage.guest, page, OPEN, None).await?;
    let ids: Vec<_> = first.threads.iter().map(|thread| thread.id).collect();
    assert_eq!(ids, all[..50], "oldest first");
    assert_eq!(first.next, Some(all[49]));
    let rest = db.threads(&stage.guest, page, OPEN, first.next).await?;
    let ids: Vec<_> = rest.threads.iter().map(|thread| thread.id).collect();
    assert_eq!((ids.as_slice(), rest.next), (&all[50..], None));
    stage.close().await
}

/// What kind of program wrote a comment is for everybody who reads it. What its owner called the token is for
/// those who may edit the page. Whoever has left the workspace is named to nobody.
#[tokio::test]
async fn a_comment_says_through_what_it_came_and_names_nobody_who_left() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let script = program(&stage, TokenScope::Write).await?;
    let said = db
        .add_comment(&script, (page, comments.open), &body("By a script.")?)
        .await?;
    let through = |token: Option<&str>| {
        let token = token.map(|name| name.to_owned().try_into()).transpose()?;
        anyhow::Ok(Some(EditedThrough::Rest { token }))
    };
    for (reader, name) in [
        (&stage.guest, None),
        (&stage.member, Some("Script")),
        (&stage.owner, Some("Script")),
    ] {
        let whole = db.thread(reader, page, comments.open).await?;
        let last = whole.comments.last().context("no comment")?;
        assert_eq!(last.id, said.id);
        let CommentAuthor::Person {
            person,
            through: by,
        } = &last.by
        else {
            anyhow::bail!("{last:?}");
        };
        assert_eq!((person.user_id, by), (a.member.id, &through(name)?));
        // At a browser.
        let CommentAuthor::Person { through: None, .. } = &whole.comments[0].by else {
            anyhow::bail!("{whole:?}");
        };
    }
    let member = a.member.id.0.to_string();
    let left = "DELETE FROM memberships WHERE user_id = $1::uuid";
    stage.test_db.run(left, &[&member]).await?;
    let whole = db.thread(&stage.guest, page, comments.open).await?;
    let authors: Vec<_> = whole.comments.iter().map(author).collect();
    assert_eq!(authors, [None, Some(a.guest.id), None]);
    assert_eq!(whole.thread.first.by, CommentAuthor::Gone);
    let named: Vec<_> = whole
        .named
        .people
        .iter()
        .map(|person| person.user_id)
        .collect();
    assert_eq!(named, [a.guest.id]);
    stage.close().await
}
