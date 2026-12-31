//! Which rows somebody gets, one part after the other, and as a file.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{AccessLevel, ApiErrorCode, Grantee, SearchRows};
use zettel_test_support::fixtures::Tree;

use super::{ask, titles};
use crate::properties::Stage;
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
        "view_id": made.table, "columns": [{ "property": "Due" }],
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
        (json!({ "layout": "board" }), ApiErrorCode::BadRequest),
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
        "page_ids": [made.seeds, made.novel, made.payroll],
        "filters": [{ "property": "Paid", "is": "exactly", "value": true }],
    });
    assert_eq!(
        titles(&ask(&stage, member, tasks, some).await?),
        ["Order seeds"]
    );
    stage.end().await
}

/// Whoever saves a view gets the rows that they can open, and none that was closed to them meanwhile.
#[tokio::test]
async fn a_file_has_the_rows_of_its_reader() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner) = (&stage.made, &stage.owner);
    let access = stage.access(owner, made.tasks).await?;
    let mut file = stage.db.rows_to_save(&access, Some(made.table)).await?;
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
    let refused = stage.db.rows_to_save(&access, Some(made.shelf)).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    stage.end().await
}
