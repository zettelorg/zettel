//! The rows of a database as one person may read them: filtered, sorted, grouped and counted.

mod between;
mod groups;
mod list;
mod model;
mod speed;

use anyhow::Result;
use serde_json::Value;
use zettel_api::{PageId, RowList};
use zettel_db::Scope;

use crate::properties::Stage;

/// The rows that somebody asks for.
async fn ask(stage: &Stage, by: &Scope, page: PageId, body: Value) -> Result<RowList> {
    let access = stage.access(by, page).await?;
    let asked = serde_json::from_value(body)?;
    Ok(stage.db.search_rows(&access, &asked).await?)
}

fn titles(rows: &RowList) -> Vec<&str> {
    rows.items.iter().map(|row| row.title.as_str()).collect()
}
