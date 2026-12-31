//! Parts of a list while somebody changes what it is sorted by.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ListPlace, NewOption, PageId};

use super::ask;
use crate::properties::{Stage, set};

/// An option that is new, or that goes, moves no row beside the others: nobody gets one twice, and nobody misses one.
#[tokio::test]
async fn an_option_that_comes_or_goes_moves_no_row() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let last = json!({ "Status": "Finished" });
    stage
        .db
        .change_page_values(member, made.payroll, &set(last)?)
        .await?;
    let part = async |after: Value| {
        let sorts = json!([{ "property": "Status" }]);
        let body = json!({ "limit": 1, "after": after, "sorts": sorts });
        let found = ask(&stage, member, tasks, body).await?;
        let [row] = <[_; 1]>::try_from(found.items).ok().context("one row")?;
        anyhow::Ok((row.id, json!(found.next)))
    };
    let mut found: Vec<PageId> = Vec::new();
    let (row, next) = part(Value::Null).await?;
    found.push(row);
    let new: NewOption = serde_json::from_value(json!({ "name": "Later" }))?;
    let first = (&new, ListPlace::First);
    let later = stage.db.create_option(member, made.status, first).await?;
    let (row, next) = part(next).await?;
    found.push(row);
    let option = (made.status, later.id);
    stage.db.delete_option(&stage.owner, option).await?;
    let (row, next) = part(next).await?;
    found.push(row);
    assert_eq!(found, [made.seeds, made.beds, made.payroll]);
    assert!(next.is_null());
    stage.end().await
}
