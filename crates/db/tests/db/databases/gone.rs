//! What becomes of a view when something that it names is deleted, and when it is brought back.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ChangeView, ChangedView, NewView, PageId, SearchRows, View, ViewId, ViewLayout};

use super::found;
use crate::properties::Stage;

async fn make(stage: &Stage, body: Value) -> Result<View> {
    let new: NewView = serde_json::from_value(body)?;
    let place = new.place()?;
    let made = stage
        .db
        .create_view(&stage.member, stage.made.tasks, (&new, place));
    Ok(made.await?)
}

async fn change(stage: &Stage, view: ViewId, body: Value) -> Result<ChangedView> {
    let change: ChangeView = serde_json::from_value(body)?;
    let place = change.place()?;
    let view = (stage.made.tasks, view);
    let changed = stage.db.change_view(&stage.member, view, (&change, place));
    Ok(changed.await?)
}

/// The rows of a view, one after the other as they come.
async fn rows(stage: &Stage, view: ViewId) -> Result<Vec<PageId>> {
    let access = stage.access(&stage.member, stage.made.tasks).await?;
    let asked: SearchRows = serde_json::from_value(json!({ "view_id": view }))?;
    let found = stage.db.search_rows(&access, &asked).await?;
    Ok(found.items.into_iter().map(|row| row.id).collect())
}

async fn seen(stage: &Stage, view: ViewId) -> Result<View> {
    let database = found(stage, &stage.member, stage.made.tasks).await?;
    let view = database.views.into_iter().find(|it| it.id == view);
    view.context("the view is there")
}

/// A board without its groups, and a calendar without its days, are tables until that is back. Whoever renames one of them
/// has nothing to do with that.
#[tokio::test]
async fn a_view_that_has_lost_its_property_is_a_table() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let calendar =
        json!({ "name": "When", "layout": "calendar", "date_property": "Due", "group_by": "Who" });
    let calendar = make(&stage, calendar).await?;
    for (view, property, layout) in [
        (made.board, made.status, ViewLayout::Board),
        (calendar.id, made.due, ViewLayout::Calendar),
    ] {
        stage.db.delete_property(&stage.owner, property).await?;
        assert_eq!(seen(&stage, view).await?.layout, ViewLayout::Table);
        assert_eq!(
            rows(&stage, view).await?,
            [made.seeds, made.beds, made.payroll],
            "{layout:?}"
        );
        let access = stage.access(&stage.member, made.tasks).await?;
        let mut file = stage.db.rows_to_save(&access, (Some(view), None)).await?;
        let lines = stage.db.next_rows_to_save(&mut file).await?;
        assert_eq!(lines.map(|lines| lines.len()), Some(3));
        let renamed = change(&stage, view, json!({ "name": "Another name" })).await?;
        assert_eq!(renamed.view.name.as_str(), "Another name");
        stage.db.restore_property(&stage.owner, property).await?;
        assert_eq!(seen(&stage, view).await?.layout, layout);
    }
    stage.end().await
}

/// A change replaces what it names, and nothing that it does not: also not what nobody sees at the moment.
#[tokio::test]
async fn a_change_leaves_what_a_deleted_column_would_bring_back() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let view = make(
        &stage,
        json!({
            "name": "This week",
            "filters": [{ "property": "Due", "is": "filled" }, { "field": "title", "is": "filled" }],
            "sorts": [{ "property": "Due" }],
        }),
    )
    .await?;
    stage.db.delete_property(&stage.owner, made.due).await?;
    change(&stage, view.id, json!({ "name": "Next week" })).await?;
    change(&stage, view.id, json!({ "position": "first" })).await?;
    change(&stage, view.id, json!({ "fits": "any" })).await?;
    let without = seen(&stage, view.id).await?;
    assert_eq!((without.filters.len(), without.sorts.len()), (1, 0));
    // What is said takes the place of all that was there.
    change(&stage, view.id, json!({ "filters": [] })).await?;
    stage.db.restore_property(&stage.owner, made.due).await?;
    let back = seen(&stage, view.id).await?;
    assert_eq!((back.filters.len(), back.sorts), (0, view.sorts));
    stage.end().await
}
