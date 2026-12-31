//! What a page of an import has beside its text: its icon, its other names, and what was said about it.

use anyhow::{Context as _, Result};
use time::{Duration, OffsetDateTime};
use zettel_api::{
    AccessLevel, Block, BlockContent, CommentAuthor, CommentBody, Icon, Inline, Mark, OtherName,
    PartOf, ThreadAnchor, ThreadId, ThreadState, Timestamp,
};
use zettel_db::body::{FirstBody, PageContent};
use zettel_db::imports::{
    ImportedComment, ImportedThread, NewItemState, PageTimes, PastTime, Progress, ResolvedBy,
};
use zettel_doc::blocks::seed_with_threads;
use zettel_test_support::fixtures::words;

use super::support::{Stage, note, page_of};

fn past(at: OffsetDateTime) -> PastTime {
    PastTime::nearest(at.into(), OffsetDateTime::now_utc())
}

fn thread(anchor: ThreadAnchor, said: &[(&str, OffsetDateTime)]) -> Result<ImportedThread> {
    let comments = said.iter().map(|(text, at)| {
        Ok(ImportedComment {
            body: CommentBody::try_from(words(text))?,
            created_at: past(*at),
            edited_at: None,
        })
    });
    Ok(ImportedThread {
        id: ThreadId::generate(),
        anchor,
        resolved: None,
        comments: comments.collect::<Result<_>>()?,
    })
}

#[tokio::test]
async fn what_was_said_about_a_page_is_there_with_it() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let item = note(0, "a", None);
    let NewItemState::Pending { page: id, .. } = &item.state else {
        anyhow::bail!("{item:?}");
    };
    let id = *id;
    let import = stage.ready(member, std::slice::from_ref(&item)).await?;
    let (job, root) = stage.started(member, import).await?;

    let now = OffsetDateTime::now_utc();
    let (long_ago, too_late) = (now - Duration::days(400), now + Duration::days(400));
    let quote = Some("Soup".to_owned().try_into()?);
    let about_words = thread(
        ThreadAnchor::Text { quote },
        &[("Salt?", long_ago), ("Yes", now)],
    )?;
    let mut about_all = thread(ThreadAnchor::Page, &[("Good", too_late)])?;
    about_all.resolved = Some((ResolvedBy::Another, past(too_late)));
    let marks = vec![Mark::Comment {
        thread_id: about_words.id,
    }];
    let text = "Soup".to_owned();
    let blocks = vec![Block::new(BlockContent::Paragraph {
        text: vec![Inline::Text { text, marks }],
    })];
    let snapshot = seed_with_threads(&blocks)?;
    let body = FirstBody::new(snapshot, &PageContent::new(blocks))?;
    let mut page = page_of(&item, &[root])?;
    page.text.body = body;
    page.text.icon = Some(Icon::try_from("🍲".to_owned())?);
    page.text.other_names = vec![OtherName::try_from("Broth".to_owned())?];

    page.text.times = Some(PageTimes::new(
        past(long_ago),
        past(long_ago + Duration::days(1)),
    ));

    // A thread in which nobody has said anything is none, and then nothing of the page is stored.
    page.text.threads = vec![thread(ThreadAnchor::Page, &[])?];
    let commit = async |page: &_| {
        let pages = std::slice::from_ref(page);
        stage
            .db
            .commit_import_pages(&stage.writer, &job, pages)
            .await
    };
    assert!(commit(&page).await.is_err());
    let there = "SELECT id::text FROM pages WHERE icon IS NOT NULL";
    assert_eq!(stage.texts(there).await?.len(), 0);

    page.text.threads = vec![about_words.clone(), about_all.clone()];
    // Twice, because the first answer was lost.
    for _ in 0..2 {
        assert_eq!(commit(&page).await?, Progress::Stored);
    }
    // Postgres has microseconds.
    let same = |found: Timestamp, at: OffsetDateTime| {
        (OffsetDateTime::from(found) - at).abs() < Duration::milliseconds(1)
    };
    let scope = stage.scope(member).await?;
    let access = stage.db.page_access(&scope, id, AccessLevel::View).await?;
    let read = stage.db.page(&access).await?;
    assert_eq!(read.icon.as_ref().map(Icon::as_str), Some("🍲"));
    assert_eq!(read.other_names, page.text.other_names);
    assert!(same(read.created_at, long_ago), "{read:?}");
    assert!(
        same(read.updated_at, long_ago + Duration::days(1)),
        "{read:?}"
    );

    let threads = stage
        .db
        .threads_of(&access, PartOf::behind(None))
        .await?
        .items;
    let [words, all] = &threads[..] else {
        anyhow::bail!("{threads:?}");
    };
    assert_eq!(
        (words.id, &words.anchor),
        (about_words.id, &about_words.anchor)
    );
    assert_eq!(
        (words.status.state(), words.replies),
        (ThreadState::Open, 1)
    );
    assert!(same(words.first.created_at, long_ago), "{words:?}");
    assert_eq!(all.status.state(), ThreadState::Resolved);
    let said: OffsetDateTime = all.first.created_at.into();
    assert!(
        said < now + Duration::days(1),
        "said in some other year: {said}"
    );
    for comment in [
        &words.first,
        words.last.as_ref().context("no answer")?,
        &all.first,
    ] {
        let CommentAuthor::Person { person, through } = &comment.by else {
            anyhow::bail!("{comment:?}");
        };
        assert_eq!((person.user_id, through), (member.id, &None));
    }
    // Nobody is told, and somebody who answers finds the thread as any other.
    assert_eq!(
        stage
            .texts("SELECT id::text FROM notifications")
            .await?
            .len(),
        0
    );
    let answer = CommentBody::try_from(zettel_test_support::fixtures::words("More"))?;
    stage
        .db
        .add_comment(&scope, (id, about_words.id), &answer)
        .await?;
    let known = stage.db.threads_on(&access).await?;
    assert_eq!(known, [about_words.id].into_iter().collect());
    stage.end().await
}
