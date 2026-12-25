//! Queries over the example `items` table.

use anyhow::Context as _;
use uuid::Uuid;
use zettel_api::{Item, ItemId, ItemName};

use crate::{Db, DbError};

/// Every stored item, oldest first.
///
/// # Errors
///
/// Fails if the query fails or a stored row is not a valid [`Item`].
pub async fn list(db: &Db) -> Result<Vec<Item>, DbError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM items ORDER BY position")
        .fetch_all(&db.pool)
        .await?;
    rows.into_iter()
        .map(|(id, name)| item_from_row(id, name))
        .collect()
}

/// Stores a new item and returns it with the id Postgres assigned.
///
/// # Errors
///
/// Fails if the insert fails.
pub async fn create(db: &Db, name: &ItemName) -> Result<Item, DbError> {
    let (id, name): (Uuid, String) =
        sqlx::query_as("INSERT INTO items (name) VALUES ($1) RETURNING id, name")
            .bind(name.as_str())
            .fetch_one(&db.pool)
            .await?;
    item_from_row(id, name)
}

/// Re-validates a stored name. The table's CHECK makes failure impossible
/// unless the schema and `ItemName` drift apart, which is a bug.
fn item_from_row(id: Uuid, name: String) -> Result<Item, DbError> {
    let name = ItemName::try_from(name)
        .with_context(|| format!("item {id} has a name that violates ItemName"))
        .map_err(DbError::Internal)?;
    Ok(Item {
        id: ItemId(id),
        name,
    })
}
