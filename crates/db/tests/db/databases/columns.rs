//! The columns of a database.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ColumnAndPlace, ListPlace, NewColumn, PageId, Property, PropertyHome,
};
use zettel_db::DbError;

use super::{columns, found};
use crate::properties::Stage;
use crate::support::refused_as;

async fn add(stage: &Stage, to: PageId, body: Value) -> Result<Property, DbError> {
    let new: NewColumn = serde_json::from_value(body).unwrap();
    let new = ColumnAndPlace::try_from(new).unwrap();
    stage.db.add_column(&stage.member, to, &new).await
}

#[tokio::test]
async fn columns_are_added_moved_and_taken_out() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let reading = made.reading;
    let stars = add(
        &stage,
        reading,
        json!({ "name": "Stars", "kind": "number", "position": "first" }),
    )
    .await?;
    assert_eq!(stars.home, PropertyHome::Database);
    let motto = add(
        &stage,
        reading,
        json!({ "property": "motto", "after_property_id": made.genre }),
    )
    .await?;
    assert_eq!(
        (motto.id, motto.home),
        (made.unused, PropertyHome::Workspace)
    );
    // There has been no tag so far.
    add(&stage, reading, json!({ "property": "Tags" })).await?;
    let now = found(&stage, member, reading).await?;
    assert_eq!(
        columns(&now),
        ["Stars", "Genre", "Motto", "Priority", "Tags"]
    );
    let moved = stage
        .db
        .move_column(member, (reading, stars.id), ListPlace::After(made.priority))
        .await?;
    let names = moved.columns.iter().map(|column| column.name.as_str());
    let names: Vec<_> = names.collect();
    assert_eq!(names, ["Genre", "Motto", "Priority", "Stars", "Tags"]);
    // It stood before all others, and goes back there.
    let was = moved.was.context("it was moved")?;
    let back = |was| stage.db.move_column(member, (reading, stars.id), was);
    let back = back(ListPlace::try_from(was)?).await?;
    assert_eq!(back.columns[0].id, stars.id);
    let was = back.was.context("it was moved")?;
    assert_eq!(was.after_property_id, Some(made.priority));
    let there = stage
        .db
        .move_column(member, (reading, stars.id), ListPlace::try_from(was)?);
    let there = there.await?.was;
    assert!(there.is_some());
    let same = stage
        .db
        .move_column(member, (reading, stars.id), ListPlace::After(made.priority));
    assert_eq!(same.await?.was, None);
    let left = stage
        .db
        .remove_column(member, (reading, made.priority))
        .await?;
    assert_eq!(columns(&left), ["Genre", "Motto", "Stars", "Tags"]);
    let again = stage.db.remove_column(member, (reading, made.priority));
    assert_eq!(refused_as(again.await), Some(ApiErrorCode::NotFound));
    // The row has kept its value.
    let values = stage.values(member, made.novel).await?;
    assert_eq!(values["Priority"]["option"]["name"], "Low");
    stage.end().await
}

#[tokio::test]
async fn a_column_that_cannot_be_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    for (page, body, code) in [
        (
            made.tasks,
            json!({ "name": "STATUS", "kind": "text" }),
            ApiErrorCode::Conflict,
        ),
        // The one of the workspace that it shows already, and a new one that would be called so.
        (
            made.tasks,
            json!({ "property": made.priority }),
            ApiErrorCode::Conflict,
        ),
        (
            made.tasks,
            json!({ "name": "priority", "kind": "text" }),
            ApiErrorCode::Conflict,
        ),
        // Of another database.
        (
            made.tasks,
            json!({ "property": made.genre }),
            ApiErrorCode::BadRequest,
        ),
        (
            made.tasks,
            json!({ "property": made.amount }),
            ApiErrorCode::BadRequest,
        ),
        (
            made.tasks,
            json!({ "name": "A", "kind": "text", "after_property_id": made.genre }),
            ApiErrorCode::BadRequest,
        ),
        (
            stage.pages.child,
            json!({ "name": "A", "kind": "text" }),
            ApiErrorCode::NotFound,
        ),
        (
            made.ledger,
            json!({ "name": "A", "kind": "text" }),
            ApiErrorCode::NotFound,
        ),
    ] {
        let refused = add(&stage, page, body.clone()).await;
        assert_eq!(refused_as(refused), Some(code), "{body}");
    }
    let own = stage
        .db
        .remove_column(member, (made.tasks, made.status))
        .await;
    assert_eq!(refused_as(own), Some(ApiErrorCode::Conflict));
    let strange = stage
        .db
        .move_column(member, (made.tasks, made.genre), ListPlace::First)
        .await;
    assert_eq!(refused_as(strange), Some(ApiErrorCode::NotFound));
    let after_itself = ListPlace::After(made.status);
    let after_itself = stage
        .db
        .move_column(member, (made.tasks, made.status), after_itself)
        .await;
    assert_eq!(refused_as(after_itself), Some(ApiErrorCode::BadRequest));
    let database = stage.access(member, made.tasks).await?;
    assert_eq!(stage.db.database(&database).await?.columns.len(), 10);
    for n in 0..90 {
        add(
            &stage,
            made.tasks,
            json!({ "name": format!("C{n}"), "kind": "text" }),
        )
        .await?;
    }
    let one_more = add(&stage, made.tasks, json!({ "name": "D", "kind": "text" })).await;
    assert_eq!(refused_as(one_more), Some(ApiErrorCode::Conflict));
    stage.end().await
}
