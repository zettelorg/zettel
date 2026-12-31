//! Which rows somebody gets, one part after the other, and as a file.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    AccessLevel, ApiErrorCode, Grantee, ListEnd, ListPlace, NewColumn, NewView, SearchRows,
};
use zettel_test_support::fixtures::Tree;

use super::{ask, titles};
use crate::properties::{Stage, set};
use crate::support::refused_as;

/// The owner cannot open one of the rows, and nothing says that there is one more.
#[tokio::test]
async fn a_row_that_somebody_cannot_open_is_not_there() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, tasks) = (&stage.made, stage.made.tasks);
    let all = ask(&stage, &stage.member, tasks, json!({})).await?;
    assert_eq!(
        (titles(&all), all.count),
        (vec!["Order seeds", "Dig the beds", "Payroll"], 3)
    );
    let of_owner = ask(&stage, &stage.owner, tasks, json!({})).await?;
    assert_eq!(
        (titles(&of_owner), of_owner.count),
        (vec!["Order seeds", "Dig the beds"], 2)
    );
    let text =
        json!({ "filters": [{ "property": "Remarks", "is": "contains", "value": "raise" }] });
    assert_eq!(
        ask(&stage, &stage.owner, tasks, text.clone()).await?.count,
        0
    );
    assert_eq!(ask(&stage, &stage.member, tasks, text).await?.count, 1);
    // Of a relation it is as if the pages were not there that somebody cannot open.
    let related = json!({ "filters": [{ "property": "Goes with", "is": "filled" }] });
    assert_eq!(ask(&stage, &stage.owner, tasks, related).await?.count, 1);
    let refused = stage
        .db
        .page_access(&stage.guest, tasks, AccessLevel::View)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    // A guest who reads the database gets its rows, and one who gets a row alone finds it as any page.
    let reading = ask(&stage, &stage.guest, made.reading, json!({})).await?;
    assert_eq!(titles(&reading), ["A long novel"]);
    let grantee = Grantee::User {
        user_id: stage.world.a.owner.id,
    };
    Tree::new(&stage.test_db, &stage.world.a)
        .grant(made.payroll_list, grantee, AccessLevel::View)
        .await?;
    assert_eq!(ask(&stage, &stage.owner, tasks, json!({})).await?.count, 3);
    stage.end().await
}

#[tokio::test]
async fn a_view_is_what_its_search_says_and_a_search_can_say_something_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let table = ask(&stage, member, tasks, json!({ "view_id": made.table })).await?;
    let names: Vec<_> = table.items[0]
        .values
        .iter()
        .map(|it| it.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Status",
            "Kind",
            "Estimate",
            "Paid",
            "Due",
            "Remarks",
            "Shop",
            "Who",
            "Goes with",
            "Priority"
        ]
    );
    assert!(table.items[0].group.is_none() && table.groups.is_empty());
    let mine = json!({
        "view_id": made.table, "columns": ["Due"],
        "filters": [{ "property": "Due", "is": "filled" }],
        "sorts": [{ "property": "Due", "direction": "descending" }],
    });
    let mine = ask(&stage, member, tasks, mine).await?;
    assert_eq!(titles(&mine), ["Dig the beds", "Order seeds"]);
    assert_eq!(mine.items[0].values.len(), 1);
    let access = stage.access(member, tasks).await?;
    for (body, code) in [
        (json!({ "view_id": made.shelf }), ApiErrorCode::NotFound),
        (json!({ "group": "none" }), ApiErrorCode::BadRequest),
        (json!({ "from": "2026-05-01" }), ApiErrorCode::BadRequest),
        (json!({ "after": "abc" }), ApiErrorCode::BadRequest),
        (
            json!({ "view_id": made.board, "after": "abc" }),
            ApiErrorCode::BadRequest,
        ),
    ] {
        let asked: SearchRows = serde_json::from_value(body.clone())?;
        let refused = stage.db.search_rows(&access, &asked).await;
        assert_eq!(refused_as(refused), Some(code), "{body}");
    }
    stage.end().await
}

/// A place is good while rows come, go and change, and only in the list that it is from.
#[tokio::test]
async fn a_part_goes_on_after_its_last_row_also_when_that_has_gone() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let part = |after: Value, down: bool| {
        let direction = if down { "descending" } else { "ascending" };
        json!({ "limit": 1, "after": after, "sorts": [{ "field": "title", "direction": direction }] })
    };
    let first = ask(&stage, member, tasks, part(Value::Null, false)).await?;
    assert_eq!((titles(&first), first.count), (vec!["Dig the beds"], 3));
    stage.db.trash_page(member, made.beds).await?;
    let next = json!(first.next.context("there are more")?);
    let second = ask(&stage, member, tasks, part(next.clone(), false)).await?;
    assert_eq!((titles(&second), second.count), (vec!["Order seeds"], 2));
    let access = stage.access(member, tasks).await?;
    let other = serde_json::from_value(part(next, true))?;
    let refused = stage.db.search_rows(&access, &other).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));
    let last = ask(&stage, member, tasks, part(json!(second.next), false)).await?;
    assert_eq!((titles(&last), last.next.clone()), (vec!["Payroll"], None));
    stage.end().await
}

/// What a calendar asks for, and whoever hears that some rows have changed.
#[tokio::test]
async fn days_and_single_rows_are_asked_for() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let days = |from: &str, to: &str| json!({ "date_property": "Due", "from": from, "to": to });
    for (from, to, found) in [
        ("2026-05-03", "2026-05-31", vec!["Order seeds"]),
        (
            "2026-05-02",
            "2026-05-02",
            vec!["Order seeds", "Dig the beds"],
        ),
        ("2026-05-04", "2026-05-31", vec![]),
        ("2026-04-01", "2026-04-30", vec![]),
    ] {
        let rows = ask(&stage, member, tasks, days(from, to)).await?;
        assert_eq!(titles(&rows), found, "{from} to {to}");
    }
    let some = json!({
        "page_ids": [made.payroll, made.novel, made.beds],
        "filters": [{ "property": "Paid", "is": "exactly", "value": false }],
        "sorts": [{ "field": "title", "direction": "descending" }],
    });
    let some = ask(&stage, member, tasks, some).await?;
    let stands: Vec<_> = some
        .items
        .iter()
        .map(|row| (row.id, row.after_page_id, row.position))
        .collect();
    let expected = [
        (made.payroll, None, Some(ListEnd::First)),
        (made.beds, Some(made.payroll), None),
    ];
    assert_eq!(stands, expected);
    assert_eq!((some.count, some.next), (2, None));
    stage.end().await
}

/// Whoever hears that a row has changed learns where it is now, in its group and with the new counts, and asks for nothing else.
#[tokio::test]
async fn a_row_that_has_changed_is_found_in_its_group() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let doing = set(json!({ "Status": "Doing" }))?;
    stage
        .db
        .change_page_values(member, made.beds, &doing)
        .await?;
    let asked = json!({ "view_id": made.board, "page_ids": [made.beds] });
    let found = ask(&stage, member, tasks, asked).await?;
    let [row] = <[_; 1]>::try_from(found.items).ok().context("one row")?;
    assert_eq!((row.after_page_id, row.position), (Some(made.seeds), None));
    assert_eq!(row.group.map(String::from), Some(made.doing.0.to_string()));
    let counts: Vec<u32> = found.groups.iter().map(|group| group.count).collect();
    assert_eq!((counts, found.count), (vec![3, 0, 0, 0], 3));
    let of_one = json!({ "view_id": made.board, "page_ids": [made.beds], "group": made.waiting });
    let of_one = ask(&stage, member, tasks, of_one).await?;
    assert_eq!((of_one.items.len(), of_one.count), (0, 0));
    stage.end().await
}

/// What a calendar keeps for when it is a board again does not put its rows in groups, nor any of them there twice.
#[tokio::test]
async fn a_calendar_has_every_row_of_its_days_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, tasks) = (&stage.made, &stage.member, stage.made.tasks);
    let both = set(json!({ "Who": ["me", stage.world.a.admin.email], "Due": "2026-05-02" }))?;
    stage
        .db
        .change_page_values(member, made.beds, &both)
        .await?;
    let view =
        json!({ "layout": "calendar", "date_property": "Due", "group_by": "Who", "name": "When" });
    let view: NewView = serde_json::from_value(view)?;
    let view = (&view, ListPlace::Last);
    let view = stage.db.create_view(member, tasks, view).await?.id;
    for days in [
        json!({}),
        json!({ "from": "2026-05-01", "to": "2026-05-31" }),
    ] {
        let mut asked = days.clone();
        asked["view_id"] = json!(view);
        let found = ask(&stage, member, tasks, asked.clone()).await?;
        assert!(found.groups.is_empty(), "{days}");
        assert_eq!(titles(&found)[..2], ["Order seeds", "Dig the beds"]);
        asked["limit"] = json!(1);
        let first = ask(&stage, member, tasks, asked.clone()).await?;
        asked["after"] = json!(first.next.context("there are more")?);
        let second = ask(&stage, member, tasks, asked).await?;
        assert_eq!(titles(&second), ["Dig the beds"]);
    }
    stage.end().await
}

/// A width freezes no list of columns: one that is made later is shown.
#[tokio::test]
async fn a_new_column_is_shown_unless_it_is_hidden() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let names = async || {
        let access = stage.access(member, made.reading).await?;
        let file = stage.db.rows_to_save(&access, (Some(made.shelf), None));
        let columns = file.await?.columns().to_vec();
        let names = columns.into_iter().map(|column| String::from(column.name));
        anyhow::Ok(names.collect::<Vec<_>>())
    };
    let change = async |body: Value| {
        let change = serde_json::from_value(body)?;
        let view = (made.reading, made.shelf);
        anyhow::Ok(stage.db.change_view(member, view, (&change, None)).await?)
    };
    change(
        json!({ "column_order": ["Priority"], "widths": [{ "property": "Genre", "width": 90 }] }),
    )
    .await?;
    let stars = serde_json::from_value::<NewColumn>(json!({ "name": "Stars", "kind": "number" }))?;
    stage
        .db
        .add_column(member, made.reading, &stars.try_into()?)
        .await?;
    assert_eq!(names().await?, ["Priority", "Genre", "Stars"]);
    change(json!({ "hidden": ["genre"] })).await?;
    assert_eq!(names().await?, ["Priority", "Stars"]);
    stage.end().await
}

/// Whoever saves a view gets the rows that they can open, and none that was closed to them meanwhile.
#[tokio::test]
async fn a_file_has_the_rows_of_its_reader() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner) = (&stage.made, &stage.owner);
    let access = stage.access(owner, made.tasks).await?;
    let mut file = stage
        .db
        .rows_to_save(&access, (Some(made.table), None))
        .await?;
    assert_eq!(file.columns().len(), 10);
    Tree::new(&stage.test_db, &stage.world.a)
        .restrict(made.beds)
        .await?;
    let lines = stage
        .db
        .next_rows_to_save(&mut file)
        .await?
        .context("some")?;
    let titles: Vec<_> = lines.iter().map(|line| line.title.as_str()).collect();
    assert_eq!(titles, ["Order seeds"]);
    assert_eq!(lines[0].values.len(), 10);
    assert_eq!(stage.db.next_rows_to_save(&mut file).await?, None);
    let refused = stage
        .db
        .rows_to_save(&access, (Some(made.shelf), None))
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    stage.end().await
}
