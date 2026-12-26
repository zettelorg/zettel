//! How many tags there may be.

use anyhow::Result;
use zettel_api::{ApiErrorCode, TagEdit, TagId};
use zettel_db::Refusal;
use zettel_test_support::fixtures::Tags;

use super::{new, rename};
use crate::tree::support::{Stage, refusal};

/// Tags that somebody has made already, and all of them on one page.
async fn many(stage: &Stage, count: usize) -> Result<Vec<TagId>> {
    let tags = Tags::new(&stage.test_db, &stage.world.a).await?;
    let made: Vec<uuid::Uuid> = sqlx::query_scalar(
        "WITH made AS (
           INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
           SELECT $1, $2, uuidv7(), 'Tag ' || i, 'grey', 'd' || lpad(i::text, 6, '0')
             FROM generate_series(1, $3) i RETURNING id, position
         ), on_the_page AS (
           INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
           SELECT $1, $4, $2, id, id FROM made
         ) SELECT id FROM made ORDER BY position",
    )
    .bind(stage.world.a.id.0)
    .bind(tags.property())
    .bind(i32::try_from(count)?)
    .bind(stage.pages.root.0)
    .fetch_all(stage.test_db.pool())
    .await?;
    Ok(made.into_iter().map(TagId).collect())
}

const fn conflict(message: &'static str) -> Option<Refusal> {
    Some(Refusal::new(ApiErrorCode::Conflict, message))
}

#[tokio::test]
async fn a_workspace_has_at_most_5000_tags() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member) = (&stage.db, &stage.member);
    let made = many(&stage, 4_999).await?;
    let last = db.create_tag(member, &new("Soup")?).await?;
    let too_many = conflict("a workspace has at most 5000 tags");
    for _ in 0..2 {
        let refused = db.create_tag(member, &new("Bread")?).await;
        assert_eq!(refusal(refused), too_many);
    }
    assert_eq!(db.tags(member).await?.len(), 5_000);
    // The others still change, and one that goes leaves its place.
    let edit: TagEdit = rename("Broth")?;
    db.edit_tag(member, last.id, &edit).await?;
    db.delete_tag(&stage.admin, made[0]).await?;
    db.create_tag(member, &new("Bread")?).await?;
    stage.close().await
}

#[tokio::test]
async fn a_page_has_at_most_100_tags() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member, page) = (&stage.db, &stage.member, stage.pages.root);
    let on_it = many(&stage, 99).await?;
    let (last, over) = (new("Soup")?, new("Bread")?);
    let last = db.create_tag(member, &last).await?.id;
    let over = db.create_tag(member, &over).await?.id;
    db.tag_page(member, page, last).await?;
    let refused = refusal(db.tag_page(member, page, over).await);
    assert_eq!(refused, conflict("a page has at most 100 tags"));
    // One that it has is no other one, and another page has places of its own.
    db.tag_page(member, page, last).await?;
    db.tag_page(member, stage.pages.child, over).await?;
    db.untag_page(member, page, on_it[0]).await?;
    db.tag_page(member, page, over).await?;
    stage.close().await
}
