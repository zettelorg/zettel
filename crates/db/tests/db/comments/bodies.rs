//! What a comment says, as it goes into the database and comes out of it.

use anyhow::{Context as _, Result};
use proptest::prelude::*;
use proptest::sample::subsequence;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;
use zettel_api::{
    CommentBody, CommentId, CommentSaid, Inline, LinkHref, Mark, PageId, PartOf, ThreadState,
    UserId,
};

use super::{author, commented, said};

const OPEN: ThreadState = ThreadState::Open;

/// Text with every kind of line end in it, and with what JSON writes in another way than it is.
fn text() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        Just("a"),
        Just("Zoë "),
        Just("\n"),
        Just("\r"),
        Just("\r\n"),
        Just(""),
        Just("\u{202e}"),
        Just("\"\\"),
        Just("\u{7}"),
    ];
    prop::collection::vec(part, 0..6).prop_map(|parts| parts.concat())
}

/// Marks in any order, some of them twice.
fn marks(links: [Mark; 2]) -> impl Strategy<Value = Vec<Mark>> {
    let [a, b] = links;
    let all = vec![
        Mark::Strike,
        Mark::Bold,
        b,
        Mark::Italic,
        Mark::Bold,
        a,
        Mark::Code,
    ];
    subsequence(all, 0..=4)
}

/// A line as somebody may send it: pieces that could be one, empty ones, and ends of lines inside of texts.
fn line(
    people: [UserId; 2],
    pages: [PageId; 2],
    links: [Mark; 2],
) -> impl Strategy<Value = Vec<Inline>> {
    let piece = prop_oneof![
        4 => (text(), marks(links)).prop_map(|(text, marks)| Inline::Text { text, marks }),
        1 => Just(Inline::LineBreak),
        1 => prop::sample::select(people.to_vec())
            .prop_map(|user_id| Inline::Mention { id: None, user_id }),
        1 => prop::sample::select(pages.to_vec()).prop_map(|page_id| Inline::PageLink { page_id }),
    ];
    prop::collection::vec(piece, 0..12)
}

/// Whatever the type takes is stored, and is the same when it is read: with a new thread, as an answer, and in
/// place of what a comment said before. So nothing is judged a second time on its way into the database, and
/// nothing can be refused there that was taken before.
#[tokio::test]
async fn whatever_is_taken_as_a_comment_is_stored_and_read_back_the_same() -> Result<()> {
    let (stage, _) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let link = |to: &str| {
        let href = LinkHref::try_from(format!("https://example.org/{to}"))?;
        anyhow::Ok(Mark::Link { href })
    };
    let lines = line(
        [a.member.id, a.guest.id],
        [page, stage.pages.restricted],
        [link("a")?, link("b")?],
    );
    let mut runner = TestRunner::deterministic();
    let mut taken = Vec::new();
    for _ in 0..400 {
        let line = lines
            .new_tree(&mut runner)
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        if let Ok(body) = CommentBody::try_from(line.current()) {
            taken.push(body);
        }
        if taken.len() == 48 {
            break;
        }
    }
    assert_eq!(taken.len(), 48, "too few lines are comments");
    let mut before: Option<&CommentBody> = None;
    for body in &taken {
        let thread = db.create_thread(&stage.member, page, body).await?;
        assert_eq!(said(&thread.first), Some(body));
        let at = (page, thread.id);
        let answer = db.add_comment(&stage.guest, at, body).await?;
        assert_eq!(said(&answer), Some(body));
        // The answer then says what the comment before this one said.
        let other = before.unwrap_or(body);
        let changed = db
            .change_comment(&stage.guest, (page, thread.id, answer.id), other)
            .await?;
        assert_eq!(said(&changed.comment), Some(other));
        let whole = db
            .thread(&stage.owner, (page, thread.id), PartOf::default())
            .await?;
        let read: Vec<_> = whole.items.iter().map(said).collect();
        assert_eq!(read, [Some(body), Some(other)]);
        before = Some(body);
    }
    stage.close().await
}

/// What is stored of a comment can be damaged, and then nobody can read that comment. Everybody still reads the
/// others, and is told who wrote the damaged one and when.
#[tokio::test]
async fn a_body_that_cannot_be_read_spoils_nothing_but_itself() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let spoil = async |comment: CommentId, body: &str| {
        let sql = "UPDATE comments SET body = $2::jsonb WHERE id = $1::uuid";
        stage
            .test_db
            .run(sql, &[&comment.0.to_string(), body])
            .await
    };
    let coloured = r#"[{"type":"text","text":"Red","marks":[{"type":"color","text":"rose","background":null}]}]"#;
    let at = (page, comments.open);
    for body in [
        coloured,
        "null",
        "[]",
        r#"{"type":"text"}"#,
        r#"[{"type":"video"}]"#,
    ] {
        assert_eq!(spoil(comments.answer, body).await?, 1);
        let list = db
            .threads(&stage.guest, page, OPEN, PartOf::default())
            .await?;
        let open = list.items.first().context("no thread")?;
        assert!(said(&open.first).is_some(), "{body}");
        let last = open.last.as_ref().context("no answer")?;
        assert_eq!((last.id, said(last)), (comments.answer, None), "{body}");
        assert_eq!(author(last), Some(a.guest.id));
        let whole = db
            .thread(&stage.guest, (page, comments.open), PartOf::default())
            .await?;
        let read: Vec<_> = whole.items.iter().map(|it| said(it).is_some()).collect();
        assert_eq!(read, [true, false], "{body}");
        // Nobody is named for what cannot be read, and the others are.
        let named: Vec<_> = whole.named.people.iter().map(|it| it.user_id).collect();
        let mut both = vec![a.member.id, a.guest.id];
        both.sort();
        assert_eq!(named, both);
    }
    // Whoever wrote it says it again, and it is a comment like any other.
    let again = super::body("Since Tuesday.")?;
    let healed = db
        .change_comment(&stage.guest, (page, comments.open, comments.answer), &again)
        .await?;
    assert_eq!(healed.was, CommentSaid::Unreadable);
    assert_eq!(said(&healed.comment), Some(&again));
    // Its author deletes it, and so does whoever has full access.
    assert_eq!(spoil(comments.answer, "[]").await?, 1);
    let _ = db
        .delete_comment(&stage.guest, (page, comments.open, comments.answer))
        .await?;
    assert_eq!(spoil(comments.question, "{}").await?, 1);
    db.set_thread_state(&stage.guest, at, ThreadState::Resolved)
        .await?;
    let _ = db
        .delete_comment(&stage.owner, (page, comments.open, comments.question))
        .await?;
    stage.close().await
}
