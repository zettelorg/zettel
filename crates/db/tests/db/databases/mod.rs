//! Databases: making one, its columns and views, and the rows that are made and moved in it.

mod columns;
mod gone;
mod make;
mod rows;
mod schema;
mod views;

use anyhow::Result;
use zettel_api::{Database, PageId};
use zettel_db::Scope;

use crate::properties::Stage;

/// A database as somebody finds it.
async fn found(stage: &Stage, by: &Scope, page: PageId) -> Result<Database> {
    Ok(stage.db.database(&stage.access(by, page).await?).await?)
}

/// What its columns are called, in their order.
fn columns(database: &Database) -> Vec<&str> {
    let columns = database.columns.iter();
    columns.map(|column| column.name.as_str()).collect()
}
