//! Rows in groups: a board, and the headings of a table.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{RowGroup, RowList};

use super::{ask, titles};
use crate::properties::{Stage, set};

/// What each group is called, and how many rows it has.
fn heads(rows: &RowList) -> Vec<(Option<&str>, u32)> {
    let groups = rows.groups.iter();
    groups.map(|it| (it.name.as_deref(), it.count)).collect()
}

#[tokio::test]
async fn a_board_has_every_option_in_its_order() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let board = ask(&stage, member, tasks, json!({ "view_id": made.board })).await?;
    let expected = [
        (Some("Doing"), 2),
        (Some("Waiting"), 1),
        (Some("Finished"), 0),
        (None, 0),
    ];
    assert_eq!(heads(&board), expected);
    assert_eq!(titles(&board), ["Order seeds", "Payroll", "Dig the beds"]);
    assert_eq!(board.count, 3);
    let of_owner = ask(
        &stage,
        &stage.owner,
        tasks,
        json!({ "view_id": made.board }),
    )
    .await?;
    assert_eq!(heads(&of_owner)[0], (Some("Doing"), 1));
    stage.end().await
}

/// Each group goes on by itself, and has every row of it once.
#[tokio::test]
async fn a_group_goes_on_by_itself() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let first = ask(
        &stage,
        member,
        tasks,
        json!({ "view_id": made.board, "limit": 1 }),
    )
    .await?;
    let doing = &first.groups[0];
    assert_eq!(
        (titles(&first), doing.count),
        (vec!["Order seeds", "Dig the beds"], 2)
    );
    let more = json!({ "view_id": made.board, "group": doing.group, "after": doing.next });
    let more = ask(&stage, member, tasks, more).await?;
    assert_eq!(
        (titles(&more), more.count, more.next.clone()),
        (vec!["Payroll"], 2, None)
    );
    assert_eq!(more.items[0].group, Some(doing.group));
    let whole = json!({ "view_id": made.board, "group": doing.group });
    assert_eq!(
        titles(&ask(&stage, member, tasks, whole).await?),
        ["Order seeds", "Payroll"]
    );
    stage.end().await
}

/// A row with two people is under each of them, and one without any is under none.
#[tokio::test]
async fn rows_are_in_groups_by_people_and_by_a_checkbox() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let both = set(json!({ "Who": ["me", stage.world.a.admin.email] }))?;
    stage
        .db
        .change_page_values(member, made.beds, &both)
        .await?;
    let people = ask(&stage, member, tasks, json!({ "group_by": "Who" })).await?;
    assert_eq!(people.groups.len(), 3);
    assert_eq!(people.count, 3, "a row is counted once");
    assert_eq!(people.items.len(), 4);
    let last = people.groups.last().context("those without")?;
    assert_eq!((last.group.group(), last.count), (RowGroup::None, 1));
    let ticks = ask(&stage, member, tasks, json!({ "group_by": "Paid" })).await?;
    let keys: Vec<Value> = ticks.groups.iter().map(|it| json!(it.group)).collect();
    assert_eq!(keys, ["false", "true"]);
    assert_eq!(heads(&ticks), [(None, 2), (None, 1)]);
    stage.end().await
}
