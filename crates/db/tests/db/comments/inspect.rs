//! What somebody finds who looks through everything that is stored of comments.

use anyhow::Result;
use zettel_db::Walk;
use zettel_db::comments::{CommentDamage, DamagedComment, InspectedComments};
use zettel_test_support::fixtures::{CommentWorld, Comments, PageWorld, words};

use super::commented;
use crate::tree::support::Stage;

/// Everything on the way, in parts of two.
async fn looked(stage: &Stage, walk: Walk) -> Result<[InspectedComments; 2]> {
    let (mut threads, mut comments) = (InspectedComments::default(), InspectedComments::default());
    let mut way = walk;
    while let Some(part) = stage.db.inspect_threads(&mut way, 2).await? {
        threads.looked_at += part.looked_at;
        threads.damaged.extend(part.damaged);
    }
    let mut way = walk;
    while let Some(part) = stage.db.inspect_comments(&mut way, 2).await? {
        comments.looked_at += part.looked_at;
        comments.damaged.extend(part.damaged);
    }
    Ok([threads, comments])
}

#[tokio::test]
async fn a_thread_without_a_comment_and_a_body_that_is_none_are_found() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (a, b, pages) = (&stage.world.a, &stage.world.b, &stage.pages);
    let elsewhere = PageWorld::create(&stage.test_db, b).await?;
    CommentWorld::create(&stage.test_db, b, &elsewhere).await?;
    let [threads, said] = looked(&stage, Walk::through_all()).await?;
    assert_eq!((threads.looked_at, threads.damaged), (8, vec![]));
    assert_eq!((said.looked_at, said.damaged), (10, vec![]));
    let [threads, said] = looked(&stage, Walk::through(a.id)).await?;
    assert_eq!((threads.looked_at, said.looked_at), (4, 5));

    // What no function leaves behind, and what a constraint does not stop.
    let fixture = Comments::new(&stage.test_db, a);
    let (empty, only) = fixture.thread(pages.root, &a.owner, &words("x")).await?;
    let only = only.0.to_string();
    let gone = "DELETE FROM comments WHERE id = $1::uuid";
    stage.test_db.run(gone, &[&only]).await?;
    for body in ["[]", "{\"type\": \"text\"}"] {
        let spoiled = "UPDATE comments SET body = $2::jsonb WHERE id = $1::uuid";
        let comment = comments.answer.0.to_string();
        stage.test_db.run(spoiled, &[&comment, body]).await?;
        let [threads, said] = looked(&stage, Walk::through_all()).await?;
        let damaged = |comment, thread, page, damage| DamagedComment {
            page,
            thread,
            comment,
            damage,
        };
        let no_comment = damaged(None, empty, pages.root, CommentDamage::Empty);
        assert_eq!((threads.looked_at, threads.damaged), (9, vec![no_comment]));
        let answer = Some(comments.answer);
        let no_body = damaged(answer, comments.open, pages.extended, CommentDamage::Body);
        assert_eq!((said.looked_at, said.damaged), (10, vec![no_body]));
        // In the other workspace nothing is wrong.
        let [threads, said] = looked(&stage, Walk::through(b.id)).await?;
        assert_eq!((threads.damaged, said.damaged), (vec![], vec![]));
    }

    // What is being removed has lost some of its rows and not others, and that is no damage.
    let deleted = "UPDATE workspaces SET deleted_at = now() WHERE id = $1::uuid";
    stage.test_db.run(deleted, &[&a.id.0.to_string()]).await?;
    let [threads, said] = looked(&stage, Walk::through_all()).await?;
    assert_eq!((threads.damaged, said.damaged), (vec![], vec![]));
    stage.close().await
}

/// The words that a thread is about are text of a page, stored for whoever reads the thread. A constraint holds
/// their length, and nothing holds that they are one line.
#[tokio::test]
async fn words_of_a_thread_that_are_no_quote_are_found() -> Result<()> {
    let (stage, comments) = commented().await?;
    let spoiled = "UPDATE comment_threads
                      SET anchor = 'detached', marked_generation = 1, marked_seq = 1, quote = $2
                    WHERE id = $1::uuid";
    let thread = comments.open.0.to_string();
    stage.test_db.run(spoiled, &[&thread, "one line"]).await?;
    let [threads, _] = looked(&stage, Walk::through_all()).await?;
    assert_eq!(threads.damaged, vec![]);
    stage.test_db.run(spoiled, &[&thread, "two\nlines"]).await?;
    let [threads, _] = looked(&stage, Walk::through_all()).await?;
    let found = DamagedComment {
        page: stage.pages.extended,
        thread: comments.open,
        comment: None,
        damage: CommentDamage::Quote,
    };
    assert_eq!(threads.damaged, vec![found]);
    stage.close().await
}
