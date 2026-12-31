//! How many threads a page has, and how many comments a thread.

use anyhow::Result;
use zettel_api::{ApiErrorCode, PartOf, WIRE_LIMITS};

use super::{body, commented, count};
use crate::support::refused_as;

#[tokio::test]
async fn a_page_has_room_for_2000_threads() -> Result<()> {
    let (stage, _) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let ids = [a.id.0, page.0, a.member.id.0].map(|id| id.to_string());
    // With the two that are there, one fewer than may be.
    let fill = "WITH new AS (
                  INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
                  SELECT $1::uuid, uuidv7(), $2::uuid, 'page', $3::uuid FROM generate_series(1, 1997)
                  RETURNING id
                ) INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
                  SELECT $1::uuid, uuidv7(), $2::uuid, new.id, $3::uuid,
                         '[{\"type\": \"text\", \"text\": \"x\", \"marks\": []}]'
                    FROM new";
    let [workspace, page_id, author] = &ids;
    let values = [workspace.as_str(), page_id, author];
    stage.test_db.run(fill, &values).await?;
    db.create_thread(&stage.guest, page, &body("The last one.")?)
        .await?;
    let on_the_page =
        "SELECT count(*)::text FROM comment_threads t JOIN pages p ON p.id = t.page_id
                        WHERE p.title = 'Notes for Gus'";
    let most = u32::try_from(WIRE_LIMITS.page_threads)?;
    assert_eq!(count(&stage, on_the_page).await?, most);
    let over = db
        .create_thread(&stage.guest, page, &body("One more.")?)
        .await;
    assert_eq!(refused_as(over), Some(ApiErrorCode::Conflict));
    // Resolved ones count as well, and another page has room.
    assert_eq!(count(&stage, on_the_page).await?, most);
    db.create_thread(&stage.member, stage.pages.root, &body("Here.")?)
        .await?;
    stage.close().await
}

#[tokio::test]
async fn a_thread_has_room_for_100_comments() -> Result<()> {
    let (stage, comments) = commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let ids = [a.id.0, page.0, comments.open.0, a.member.id.0].map(|id| id.to_string());
    let fill = "INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
                SELECT $1::uuid, uuidv7(), $2::uuid, $3::uuid, $4::uuid,
                       '[{\"type\": \"text\", \"text\": \"x\", \"marks\": []}]'
                  FROM generate_series(1, 97)";
    let [workspace, page_id, thread, author] = &ids;
    let values = [workspace.as_str(), page_id, thread, author];
    stage.test_db.run(fill, &values).await?;
    let at = (page, comments.open);
    db.add_comment(&stage.guest, at, &body("The last one.")?)
        .await?;
    // They come in parts, and all the parts together are the thread.
    let (mut read, mut after) = (0, None);
    loop {
        let part = db
            .thread(&stage.member, (page, comments.open), PartOf::behind(after))
            .await?;
        assert_eq!(part.thread.replies, 99);
        read += part.items.len();
        after = part.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(read, WIRE_LIMITS.thread_comments);
    let over = db.add_comment(&stage.guest, at, &body("One more.")?).await;
    assert_eq!(refused_as(over), Some(ApiErrorCode::Conflict));
    stage.close().await
}
