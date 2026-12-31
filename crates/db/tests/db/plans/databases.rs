//! Properties and databases: what somebody reads of them, and what is asked in the middle of a change.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    AccessLevel, ChangeView, ColumnAndPlace, ListPlace, NewColumn, NewRow, NewView, PageId,
    PropertyId, RowDraft, RowMove, SearchRows, ViewId,
};
use zettel_db::Scope;

use super::Round;
use super::filled::Filled;
use crate::properties::{edits, set};

const REGISTER: &str = "SELECT register::text FROM base WHERE $1 = ''";
const ENTRY: &str = "SELECT id::text FROM entry WHERE n = $1::int";
const NOTE: &str = "SELECT note::text FROM base WHERE $1 = ''";
const LEVEL: &str = "SELECT level::text FROM base WHERE $1 = ''";

async fn register(filled: &Filled) -> Result<PageId> {
    let found = filled.id(REGISTER, "").await?;
    Ok(PageId(found.context("there is one")?))
}

async fn entry(filled: &Filled, n: &str) -> Result<PageId> {
    Ok(PageId(filled.id(ENTRY, n).await?.context("there is one")?))
}

fn asked(body: Value) -> Result<SearchRows> {
    Ok(serde_json::from_value(body)?)
}

pub(super) async fn reads(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    round
        .ask((who, "the properties"), db.properties(scope))
        .await?;
    let register = register(filled).await?;
    for page in [
        filled.sheet(7)?,
        filled.sheet(7010)?,
        entry(filled, "7").await?,
        filled.nest.last,
    ] {
        let access = db.page_access(scope, page, AccessLevel::View);
        if let Some(access) = round.ask((who, "access to a page"), access).await? {
            round
                .ask((who, "its properties"), db.page_properties(&access))
                .await?;
        }
    }
    let access = db.page_access(scope, register, AccessLevel::View);
    let Some(access) = round.ask((who, "access to a database"), access).await? else {
        return Ok(());
    };
    round.ask((who, "a database"), db.database(&access)).await?;
    for name in [LEVEL, NOTE] {
        let id = PropertyId(filled.id(name, "").await?.context("there is one")?);
        round
            .ask((who, "one property"), db.property(scope, id))
            .await?;
    }
    for (what, body) in [
        ("rows", json!({})),
        (
            "rows by a filter",
            json!({
                "filters": [
                    { "property": "Note", "is": "contains", "value": "7" },
                    { "field": "title", "is": "lacks", "value": "9" },
                    { "property": "Of", "is": "none_of", "value": [filled.sheet(7)?] },
                ],
                "sorts": [{ "property": "Size", "direction": "descending" }, { "field": "title" }],
            }),
        ),
        ("a board", json!({ "group_by": "Level" })),
        (
            "where some rows are",
            json!({ "group_by": "Level", "page_ids": [entry(filled, "7").await?] }),
        ),
        ("a board of people", json!({ "group_by": "Who" })),
        (
            "rows by a tag",
            json!({ "filters": [{ "property": "Tags", "is": "any_of", "value": ["Label 1"] }] }),
        ),
    ] {
        round
            .ask((who, what), db.search_rows(&access, &asked(body)?))
            .await?;
    }
    let file = round
        .ask((who, "a file"), db.rows_to_save(&access, (None, None)))
        .await?;
    if let Some(mut file) = file {
        round
            .ask((who, "lines of a file"), db.next_rows_to_save(&mut file))
            .await?;
    }
    Ok(())
}

pub(super) async fn changes(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    let (register, row) = (register(filled).await?, entry(filled, "8").await?);
    let values = json!({ "Level": "", "Size": 3, "Of": [filled.sheet(7)?, filled.sheet(9)?], "Note": "Other" });
    round
        .ask(
            (who, "values"),
            db.change_page_values(scope, row, &set(values)?),
        )
        .await?;
    let tags = edits(json!({ "add": { "Tags": ["Label 1"] } }))?;
    round
        .ask(
            (who, "tags as a value"),
            db.change_page_values(scope, row, &tags),
        )
        .await?;
    let new: NewRow = serde_json::from_value(
        json!({ "title": "New", "values": { "Size": 1 }, "after_page_id": row }),
    )?;
    let draft = RowDraft::read(new, register)?;
    let made = round
        .ask((who, "a row"), db.create_row(scope, register, &draft))
        .await?;
    let made = made.context("they may write")?.id;
    let to = json!({ "values": { "Level": "High" }, "before_page_id": row });
    let to = RowMove::read(&serde_json::from_value(to)?, register)?;
    round
        .ask(
            (who, "a row that is dragged"),
            db.move_row(scope, (register, made), &to),
        )
        .await?;
    let several = [
        (row, set(json!({ "Size": 5 }))?),
        (made, set(json!({ "Size": 6 }))?),
    ];
    round
        .ask(
            (who, "several rows"),
            db.change_rows(scope, register, &several),
        )
        .await?;
    let column: NewColumn = serde_json::from_value(
        json!({ "name": format!("Of {who}"), "kind": "relation", "relates_to": register }),
    )?;
    let column = ColumnAndPlace::try_from(column)?;
    let column = round
        .ask((who, "a column"), db.add_column(scope, register, &column))
        .await?;
    let column = column.context("they may write")?.id;
    round
        .ask(
            (who, "a column that moves"),
            db.move_column(scope, (register, column), ListPlace::First),
        )
        .await?;
    let name =
        serde_json::from_value(json!({ "name": format!("About {who}"), "relates_to": register }))?;
    round
        .ask(
            (who, "a name of a column"),
            db.change_property(scope, column, &name),
        )
        .await?;
    let level = PropertyId(filled.id(LEVEL, "").await?.context("there is one")?);
    let name = serde_json::from_value(json!({ "name": "Levels" }))?;
    round
        .ask(
            (who, "a name of the workspace"),
            db.change_property(scope, level, &name),
        )
        .await?;
    let view: NewView = serde_json::from_value(json!({
        "name": "Mine",
        "filters": [
            { "property": "Of", "is": "any_of", "value": [filled.sheet(7)?] },
            { "property": "Tags", "is": "none_of", "value": ["Label 1"] },
        ],
    }))?;
    let view = round
        .ask(
            (who, "a view"),
            db.create_view(scope, register, (&view, ListPlace::Last)),
        )
        .await?;
    let view: ViewId = view.context("they may write")?.id;
    let change: ChangeView = serde_json::from_value(json!({ "name": "Ours" }))?;
    round
        .ask(
            (who, "a view that changes"),
            db.change_view(scope, (register, view), (&change, None)),
        )
        .await?;
    // Back to its name, for whoever comes next.
    let name = serde_json::from_value(json!({ "name": "Level" }))?;
    let _ = db.change_property(scope, level, &name).await;
    Ok(())
}
