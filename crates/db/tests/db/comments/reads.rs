//! Who reads the threads of a page, and what they are told in them.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, CommentAuthor, EditedThrough, InParts, Inline, PageId, PartOf, RestrictKeep,
    Thread, ThreadAnchor, ThreadId, ThreadList, ThreadState, ThreadStatus, ThreadWithComments,
    TokenScope,
};
use zettel_db::{Db, DbError, PageAccess, Scope};
use zettel_test_support::fixtures::{CommentWorld, Comments, words};

use super::{author, body, commented, page_to_view, program, said, shown, text_of};
use crate::support::refused_as;
use crate::tree::support::{Stage, VIEW, refusal};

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
        let open = db.threads(reader, page, OPEN, PartOf::default()).await?;
        assert_eq!(open.next, None);
        let [thread] = open.items.as_slice() else {
            anyhow::bail!("{open:?}");
        };
        assert_eq!((thread.id, thread.page_id), (comments.open, page));
        assert_eq!(thread.anchor, ThreadAnchor::Page);
        assert_eq!(thread.status, ThreadStatus::Open);
        let question = (Some(a.member.id), CommentWorld::QUESTION.to_owned(), 1);
        assert_eq!(shown(thread), question);
        let last = thread.last.as_ref().context("no last comment")?;
        assert_eq!((last.id, author(last)), (comments.answer, Some(a.guest.id)));
        assert_eq!(text_of(last), CommentWorld::ANSWER);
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

        let whole = db
            .thread(reader, (page, comments.open), PartOf::default())
            .await?;
        assert_eq!(&whole.thread, thread);
        let ids: Vec<_> = whole.items.iter().map(|comment| comment.id).collect();
        assert_eq!(ids, [comments.question, comments.answer]);
        assert_eq!(whole.named, open.named);
        // With no more than `view`.
        assert_eq!(
            db.threads(reader, view, OPEN, PartOf::default())
                .await?
                .items
                .len(),
            1
        );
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
        let list = db
            .threads(reader, pages.extended, resolved, PartOf::default())
            .await?;
        let [thread] = list.items.as_slice() else {
            anyhow::bail!("{list:?}");
        };
        assert_eq!(thread.id, comments.resolved);
        let ThreadStatus::Resolved { by: Some(by), .. } = &thread.status else {
            anyhow::bail!("{thread:?}");
        };
        assert_eq!(by.user_id, a.member.id);
        assert_eq!(thread.last, None);
        let line = said(&thread.first).context("it cannot be read")?.as_slice();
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
        let whole = db
            .thread(
                reader,
                (pages.extended, comments.resolved),
                PartOf::default(),
            )
            .await?;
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
    let list = stage
        .db
        .threads(reader, page, OPEN, PartOf::default())
        .await;
    let one = stage
        .db
        .thread(reader, (page, thread), PartOf::default())
        .await;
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
        let unknown = db
            .thread(reader, (nowhere, comments.secret), PartOf::default())
            .await;
        let hidden = db
            .thread(
                reader,
                (pages.restricted, comments.secret),
                PartOf::default(),
            )
            .await;
        assert_eq!(refusal(hidden), refusal(unknown));
    }
    let member = &stage.member;
    let secret = db
        .thread(
            member,
            (pages.restricted, comments.secret),
            PartOf::default(),
        )
        .await?;
    assert_eq!(text_of(&secret.items[0]), CommentWorld::SECRET);
    // A thread is on its page and on no other.
    let moved = db
        .thread(member, (pages.extended, comments.secret), PartOf::default())
        .await;
    let none = db.thread(
        member,
        (pages.extended, ThreadId::generate()),
        PartOf::default(),
    );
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
    let list = db
        .threads(&stage.member, trashed, OPEN, PartOf::default())
        .await?;
    assert_eq!(list.items.len(), 1);
    let old = db
        .thread(&stage.member, (trashed, comments.old), PartOf::default())
        .await?;
    assert_eq!(text_of(&old.items[0]), CommentWorld::OLD);
    stage.close().await
}

#[tokio::test]
async fn a_list_goes_on_after_the_last_thread_of_a_part() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let fixture = Comments::new(&stage.test_db, a);
    let part = usize::from(ThreadList::MOST);
    let mut all = vec![comments.open];
    for number in 0..part {
        let line = words(&format!("Thread {number}"));
        all.push(fixture.thread(page, &a.member, &line).await?.0);
    }
    let first = db
        .threads(&stage.guest, page, OPEN, PartOf::default())
        .await?;
    let ids: Vec<_> = first.items.iter().map(|thread| thread.id).collect();
    assert_eq!(ids, all[..part], "oldest first");
    assert_eq!(first.next, Some(all[part - 1]));
    let rest = db
        .threads(&stage.guest, page, OPEN, PartOf::behind(first.next))
        .await?;
    let ids: Vec<_> = rest.items.iter().map(|thread| thread.id).collect();
    assert_eq!((ids.as_slice(), rest.next), (&all[part..], None));
    stage.close().await
}

/// The number of open threads is that of the page: the same in every part, also in a list of the resolved ones.
#[tokio::test]
async fn a_list_says_how_many_threads_of_the_page_are_open() -> Result<()> {
    let (stage, _) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let fixture = Comments::new(&stage.test_db, a);
    let part = usize::from(ThreadList::MOST);
    for number in 0..part {
        let line = words(&format!("Thread {number}"));
        fixture.thread(page, &a.member, &line).await?;
    }
    // One was there before, and one that is resolved.
    let open = u32::try_from(part)? + 1;
    let first = db
        .threads(&stage.guest, page, OPEN, PartOf::default())
        .await?;
    let rest = db
        .threads(&stage.guest, page, OPEN, PartOf::behind(first.next))
        .await?;
    let resolved = db
        .threads(&stage.guest, page, ThreadState::Resolved, PartOf::default())
        .await?;
    assert_eq!((first.items.len(), rest.items.len()), (part, 1));
    assert_eq!(resolved.items.len(), 1);
    for list in [first, rest, resolved] {
        assert_eq!(list.open_threads, open);
    }
    stage.close().await
}

/// Each part of a thread has the thread itself, with its first comment and its last, and says where it goes on
/// only if it does.
#[tokio::test]
async fn a_thread_goes_on_after_the_last_comment_of_a_part() -> Result<()> {
    let (stage, _) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let fixture = Comments::new(&stage.test_db, a);
    let part = usize::from(ThreadWithComments::MOST);
    let (thread, first) = fixture.thread(page, &a.member, &words("One")).await?;
    let mut all = vec![first];
    let ids = |whole: &ThreadWithComments| whole.items.iter().map(|it| it.id).collect::<Vec<_>>();
    for number in 1..=part {
        // A thread that is just one part long ends there.
        let whole = db
            .thread(&stage.guest, (page, thread), PartOf::default())
            .await?;
        assert_eq!((ids(&whole), whole.next), (all.clone(), None), "{number}");
        let line = words(&format!("Comment {number}"));
        all.push(fixture.answer((page, thread), &a.guest, &line).await?);
    }
    let begins = db
        .thread(&stage.guest, (page, thread), PartOf::default())
        .await?;
    assert_eq!(ids(&begins), all[..part]);
    assert_eq!(begins.next, Some(all[part - 1]));
    let ends = db
        .thread(&stage.guest, (page, thread), PartOf::behind(begins.next))
        .await?;
    assert_eq!((ids(&ends), ends.next), (vec![all[part]], None));
    let behind = db
        .thread(
            &stage.guest,
            (page, thread),
            PartOf::behind(Some(all[part])),
        )
        .await?;
    assert_eq!((ids(&behind), behind.next), (Vec::new(), None));
    for whole in [&begins, &ends, &behind] {
        let thread = &whole.thread;
        let last = thread.last.as_ref().map(|it| it.id);
        assert_eq!((thread.first.id, last), (all[0], Some(all[part])));
        assert_eq!(usize::try_from(thread.replies)?, part);
    }
    stage.close().await
}

/// The statement that reads threads gives them to nobody who cannot read their page, and it does so by itself:
/// it is asked first, and whoever it gives a thread gets that thread. Only somebody who got none is then asked
/// about with `page_access`, for the words of the refusal. So this fails if `readable_threads!` lets somebody at
/// a page that they cannot read, whatever `page_access` says of them.
#[tokio::test]
async fn the_statement_itself_gives_no_thread_to_somebody_who_cannot_read_its_page() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    Comments::new(&stage.test_db, &stage.world.a)
        .resolve(comments.secret, &stage.world.a.member)
        .await?;
    let elsewhere = crate::support::scope(db, &stage.world.b.owner, stage.world.b.id).await?;
    let confined = stage.program_for(pages.team.id).await?;
    let at = (pages.restricted, comments.secret);
    let not_found = Some(ApiErrorCode::NotFound);
    for reader in [
        &stage.owner,
        &stage.admin,
        &stage.guest,
        &elsewhere,
        &confined,
    ] {
        for state in ThreadState::ALL {
            let list = db
                .threads(reader, pages.restricted, *state, PartOf::default())
                .await;
            assert_eq!(refused_as(list), not_found, "{state:?}");
        }
        for after in [None, Some(comments.secret_comment)] {
            let one = db.thread(reader, at, PartOf::behind(after)).await;
            assert_eq!(refused_as(one), not_found);
        }
    }
    let whole = db.thread(&stage.member, at, PartOf::default()).await?;
    assert_eq!(whole.items.len(), 1);
    stage.close().await
}

/// All threads of a page in any state, part by part, as an export reads them.
async fn in_any_state(db: &Db, page: &PageAccess) -> Result<Vec<Thread>> {
    let (mut all, mut after) = (Vec::new(), None);
    loop {
        let part = db.threads_of(page, PartOf::behind(after)).await?;
        all.extend(part.items);
        match part.next {
            Some(next) => after = Some(next),
            None => return Ok(all),
        }
    }
}

/// What the list gives of a page in each state, part by part, put together by age.
async fn in_each_state(db: &Db, reader: &Scope, page: PageId) -> Result<Vec<Thread>> {
    let mut all = Vec::new();
    for state in ThreadState::ALL {
        let mut after = None;
        loop {
            let part = db
                .threads(reader, page, *state, PartOf::behind(after))
                .await?;
            all.extend(part.items);
            match part.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
    }
    all.sort_by_key(|thread| thread.id);
    Ok(all)
}

/// **Whoever goes through all threads of a page, as an export does, gets those of the list and no other.** It
/// is one statement for both, so everybody is asked about every page here, and what they get in any state is
/// what the list gives them in each. What a page was to somebody before it was closed to them lets them at
/// nothing: the first part is empty, as for a page without threads, and whoever goes on is refused as by the
/// list.
#[tokio::test]
async fn all_threads_of_a_page_are_those_of_its_list_and_none_once_it_is_closed() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let fixture = Comments::new(&stage.test_db, a);
    // More than one part, and every third one is resolved.
    let mut on_child = Vec::new();
    for number in 0..usize::from(ThreadList::MOST) + 5 {
        let line = words(&format!("Thread {number}"));
        let (thread, _) = fixture.thread(pages.child, &a.member, &line).await?;
        if number % 3 == 0 {
            fixture.resolve(thread, &a.owner).await?;
        }
        on_child.push(thread);
    }
    let elsewhere = crate::support::scope(db, &stage.world.b.owner, stage.world.b.id).await?;
    let confined = stage.program_for(pages.team.id).await?;
    let reads = program(&stage, TokenScope::Read).await?;
    let everybody = [
        &stage.owner,
        &stage.admin,
        &stage.member,
        &stage.guest,
        &elsewhere,
        &confined,
        &reads,
    ];
    let everywhere = [
        pages.root,
        pages.child,
        pages.extended,
        pages.restricted,
        pages.trashed,
    ];
    let mut read = 0;
    for reader in everybody {
        for page in everywhere {
            let open = match db.page_access(reader, page, VIEW).await {
                Ok(open) => open,
                Err(DbError::Refused(_)) => continue,
                Err(other) => return Err(other.into()),
            };
            let all = in_any_state(db, &open).await?;
            assert_eq!(all, in_each_state(db, reader, page).await?);
            read += all.len();
        }
    }
    assert!(read > on_child.len(), "{read}");
    let ids = |threads: Vec<Thread>| threads.iter().map(|thread| thread.id).collect::<Vec<_>>();
    let before = db.page_access(&stage.member, pages.child, VIEW).await?;
    assert_eq!(ids(in_any_state(db, &before).await?), on_child);
    let extended = db.page_access(&stage.guest, pages.extended, VIEW).await?;
    let both = [comments.open, comments.resolved];
    assert_eq!(ids(in_any_state(db, &extended).await?), both);

    let first = db.threads_of(&before, PartOf::default()).await?;
    assert_eq!(
        first.next,
        Some(on_child[usize::from(ThreadList::MOST) - 1])
    );
    db.restrict_page(&stage.owner, pages.child, RestrictKeep::OnlyMe)
        .await?;
    let closed = db.threads_of(&before, PartOf::default()).await?;
    assert_eq!((closed.items.len(), closed.next), (0, None));
    assert_eq!(closed.named.people, []);
    let further = db.threads_of(&before, PartOf::behind(first.next)).await;
    assert_eq!(refused_as(further), Some(ApiErrorCode::NotFound));
    // The owner reads it still, and after the last thread there is nothing, which is no refusal.
    let theirs = db.page_access(&stage.owner, pages.child, VIEW).await?;
    let end = db
        .threads_of(&theirs, PartOf::behind(on_child.last().copied()))
        .await?;
    assert_eq!((end.items.len(), end.next), (0, None));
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
        let whole = db
            .thread(reader, (page, comments.open), PartOf::default())
            .await?;
        let last = whole.items.last().context("no comment")?;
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
        let CommentAuthor::Person { through: None, .. } = &whole.items[0].by else {
            anyhow::bail!("{whole:?}");
        };
    }
    let member = a.member.id.0.to_string();
    let left = "DELETE FROM memberships WHERE user_id = $1::uuid";
    stage.test_db.run(left, &[&member]).await?;
    let whole = db
        .thread(&stage.guest, (page, comments.open), PartOf::default())
        .await?;
    let authors: Vec<_> = whole.items.iter().map(author).collect();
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
