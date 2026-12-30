//! What the tables of tags refuse, whatever a function that writes to them forgets.

use anyhow::Result;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, BlockColor, PageId, TagId, WorkspaceId};
use zettel_db::DbError;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, TagWorld, Tags};

use crate::support::world;
use crate::tenancy::code;

const PUT: &str =
    "INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
                   VALUES ($1, $2, $3, $4, $4)";

/// Puts a tag on a page.
async fn put(
    db: &TestDb,
    (workspace, property): (WorkspaceId, Uuid),
    page: PageId,
    tag: TagId,
) -> Result<(), DbError> {
    let put = sqlx::query(PUT).bind(workspace.0).bind(page.0);
    let put = put.bind(property).bind(tag.0).execute(db.pool()).await;
    put.map(drop).map_err(DbError::from)
}

#[tokio::test]
async fn two_tags_of_a_workspace_differ_in_more_than_case() -> Result<()> {
    let (db, world, _) = world().await?;
    let tags = Tags::new(&db, &world.a).await?;
    tags.tag("Soup", BlockColor::Blue, &[]).await?;
    let again = tags.tag("sOUP", BlockColor::Rose, &[]).await;
    let refused = again.unwrap_err().downcast::<sqlx::Error>()?;
    let refused: Result<(), _> = Err(DbError::from(refused));
    let Err(DbError::Constraint { constraint, .. }) = &refused else {
        anyhow::bail!("{refused:?}");
    };
    assert_eq!(constraint.field(), Some("name"));
    assert_eq!(code(refused), Some(ApiErrorCode::Conflict));
    // Each workspace has its own.
    let elsewhere = Tags::new(&db, &world.b).await?;
    elsewhere.tag("Soup", BlockColor::Blue, &[]).await?;
    db.close().await
}

/// The tags of a workspace are made with its first tag, under the name "Tags". No other property of the
/// workspace takes that name before, or the first tag could not be made.
#[tokio::test]
async fn no_other_property_of_a_workspace_is_called_tags() -> Result<()> {
    let (db, world, _) = world().await?;
    let workspace = world.a.id.0.to_string();
    let named = "INSERT INTO properties (workspace_id, id, name, type)
                 VALUES ($1::uuid, $2::uuid, $3, 'text')";
    for name in ["Tags", "tAGS"] {
        let id = Uuid::now_v7().to_string();
        let refused = db.run(named, &[&workspace, &id, name]).await;
        let refused = format!("{:#}", refused.unwrap_err());
        assert!(refused.contains("properties_tags_name_check"), "{refused}");
    }
    let id = Uuid::now_v7().to_string();
    db.run(named, &[&workspace, &id, "Tagged"]).await?;
    let tags = Tags::new(&db, &world.a).await?;
    tags.tag("Soup", BlockColor::Blue, &[]).await?;
    db.close().await
}

#[tokio::test]
async fn a_page_has_no_tag_of_another_workspace() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let elsewhere = PageWorld::create(&db, &world.b).await?;
    let tags = TagWorld::create(&db, &world.a, &pages).await?;
    let foreign = TagWorld::create(&db, &world.b, &elsewhere).await?;
    let here = (world.a.id, Tags::new(&db, &world.a).await?.property());
    let there = Tags::new(&db, &world.b).await?.property();

    put(&db, here, pages.root, tags.unused).await?;
    let root = pages.root;
    let unknown = Some(ApiErrorCode::NotFound);
    let refused = put(&db, here, root, foreign.unused).await;
    assert_eq!(code(refused), unknown);
    let refused = put(&db, (world.a.id, there), root, foreign.unused).await;
    assert_eq!(code(refused), unknown);
    // The workspace is locked while a page gets a tag, so this can only be a bug.
    let refused = put(&db, here, elsewhere.root, tags.unused).await;
    assert!(matches!(refused, Err(DbError::Internal(_))), "{refused:?}");
    db.close().await
}

#[tokio::test]
async fn a_workspace_has_one_property_for_tags() -> Result<()> {
    let (db, world, _) = world().await?;
    let first = Tags::new(&db, &world.a).await?.property();
    assert_eq!(Tags::new(&db, &world.a).await?.property(), first);
    let second = sqlx::query(
        "INSERT INTO properties (workspace_id, id, name, type, role)
         VALUES ($1, uuidv7(), 'Labels', 'multi_select', 'tags')",
    );
    let second = second.bind(world.a.id.0).execute(db.pool()).await;
    assert!(second.is_err(), "there are two");
    db.close().await
}

/// A tag goes off every page with it, and a page takes nothing but its own.
#[tokio::test]
async fn nothing_is_left_of_a_deleted_tag_or_page() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let tags = TagWorld::create(&db, &world.a, &pages).await?;
    let on = async |tag: TagId| -> Result<Vec<Uuid>> {
        let on = "SELECT page_id FROM property_values WHERE option_id = $1 ORDER BY page_id";
        Ok(sqlx::query_scalar(on)
            .bind(tag.0)
            .fetch_all(db.pool())
            .await?)
    };
    assert_eq!(on(tags.read_me).await?, [pages.child.0, pages.extended.0]);
    sqlx::query("DELETE FROM property_options WHERE id = $1")
        .bind(tags.read_me.0)
        .execute(db.pool())
        .await?;
    assert!(on(tags.read_me).await?.is_empty());
    assert_eq!(on(tags.internal).await?, [pages.child.0, pages.trashed.0]);
    sqlx::query("DELETE FROM pages WHERE id = $1")
        .bind(pages.trashed_child.0)
        .execute(db.pool())
        .await?;
    sqlx::query("DELETE FROM pages WHERE id = $1")
        .bind(pages.trashed.0)
        .execute(db.pool())
        .await?;
    assert_eq!(on(tags.internal).await?, [pages.child.0]);
    db.close().await
}
