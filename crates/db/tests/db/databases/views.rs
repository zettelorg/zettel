//! The views of a database: what is stored of them, and what each of their readers gets.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ChangeView, ChangedView, MissingInView, NewView, PageId, View, ViewId, ViewLayout,
};
use zettel_db::{DbError, Scope};

use super::found;
use crate::properties::Stage;
use crate::support::refused_as;

async fn make(stage: &Stage, by: &Scope, page: PageId, body: Value) -> Result<View, DbError> {
    let new: NewView = serde_json::from_value(body).unwrap();
    let place = new.place().unwrap();
    stage.db.create_view(by, page, (&new, place)).await
}

async fn change(
    stage: &Stage,
    by: &Scope,
    id: ViewId,
    body: Value,
) -> Result<ChangedView, DbError> {
    let change: ChangeView = serde_json::from_value(body).unwrap();
    let place = change.place().unwrap();
    let view = (stage.made.tasks, id);
    stage.db.change_view(by, view, (&change, place)).await
}

fn week(stage: &Stage) -> Value {
    json!({
        "name": "This week",
        "layout": "calendar",
        "date_property": "due",
        "group_by": "who",
        "filters": [
            { "property": "Due", "is": "within", "value": "today/today+7" },
            { "property": "STATUS", "is": "any_of", "value": ["doing", stage.made.waiting] },
            { "property": "Who", "is": "exactly", "value": "me" },
        ],
        "filter_groups": [{ "fits": "any", "filters": [
            { "field": "title", "is": "contains", "value": "seed" },
            { "property": "Goes with", "is": "none_of", "value": [stage.pages.extended] },
        ] }],
        "sorts": [{ "property": "Estimate", "direction": "descending" }, { "field": "title" }],
        "column_order": ["Paid", "Priority"],
        "hidden": ["Shop"],
        "widths": [{ "property": "Paid", "width": 80 }, { "field": "title", "width": 320 }],
        "after_view_id": stage.made.table,
    })
}

#[tokio::test]
async fn a_view_names_everything_by_its_id_and_a_change_of_it_can_be_undone() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let view = make(&stage, member, made.tasks, week(&stage)).await?;
    assert_eq!(view.layout, ViewLayout::Calendar);
    assert_eq!(
        (view.date_property, view.group_by),
        (Some(made.due), Some(made.who))
    );
    let filters = serde_json::to_value(&view.filters)?;
    assert_eq!(filters[1]["property"], json!(made.status));
    let mut options = vec![made.doing, made.waiting];
    options.sort();
    assert_eq!(filters[1]["value"], json!(options));
    assert_eq!(filters[2]["value"], json!(["me"]), "whoever reads the view");
    assert!(!view.in_part);
    let there = found(&stage, member, made.tasks).await?.views;
    assert_eq!(
        there.iter().map(|it| it.id).collect::<Vec<_>>(),
        [made.table, view.id, made.board]
    );
    assert_eq!(there[1], view);

    let body =
        json!({ "name": "Next", "sorts": [], "group_by": "", "expected_version": view.version });
    let changed = change(&stage, member, view.id, body).await?;
    assert_ne!(changed.view.version, view.version);
    assert_eq!((changed.view.sorts.len(), changed.view.group_by), (0, None));
    assert_eq!(changed.view.filters, view.filters, "what is left out stays");
    let was = serde_json::to_value(changed.was.context("it was another one")?)?;
    let undone = change(&stage, member, view.id, was).await?.view;
    let version = undone.version;
    assert_eq!(
        undone,
        View {
            version,
            ..view.clone()
        }
    );

    // Nobody saves over what they have not seen.
    let late = json!({ "name": "Late", "expected_version": view.version });
    let late = change(&stage, member, view.id, late).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::ValueChanged));
    let same = change(&stage, member, view.id, json!({ "name": "This week" })).await?;
    assert_eq!((same.was, same.view.version), (None, version));
    let first = change(&stage, member, view.id, json!({ "position": "first" })).await?;
    assert_eq!(first.view.version, version, "its place is not what it says");
    let back = first.was.context("it stood elsewhere")?;
    assert_eq!(
        (back.after_view_id, back.expected_version),
        (Some(made.table), Some(version))
    );
    assert_eq!(
        found(&stage, member, made.tasks).await?.views[0].id,
        view.id
    );
    stage.end().await
}

#[tokio::test]
async fn a_view_that_cannot_be_is_refused_with_what_can() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let test = |property: &str, is: &str, value: Value| json!({ "name": "A", "filters": [{ "property": property, "is": is, "value": value }] });
    for (body, words) in [
        (json!({ "name": "A", "layout": "board" }), "a board needs"),
        (
            json!({ "name": "A", "layout": "calendar" }),
            "a calendar needs",
        ),
        (
            json!({ "name": "A", "group_by": "Estimate" }),
            "rows are in groups by",
        ),
        (
            json!({ "name": "A", "date_property": "Status" }),
            "a calendar shows rows by",
        ),
        (
            json!({ "name": "A", "sorts": [{ "property": "Who" }] }),
            "rows are not sorted by it",
        ),
        (
            json!({ "name": "A", "sorts": [{ "field": "created_by" }] }),
            "rows are not sorted by it",
        ),
        (
            json!({ "name": "A", "sorts": [{ "field": "title", "property": "Due" }] }),
            "one of `property` and `field`",
        ),
        (
            json!({ "name": "A", "hidden": ["Genre"] }),
            "you can see no property",
        ),
        (
            json!({ "name": "A", "widths": [{ "field": "created_at", "width": 80 }] }),
            "a view has widths of",
        ),
        (
            test("Estimate", "contains", json!("3")),
            "a number is compared with",
        ),
        (
            test("Due", "before", json!("soon")),
            "days are compared with",
        ),
        (
            test("Status", "any_of", json!(["Done"])),
            "There are: \"Doing\"",
        ),
        // Somebody has begun it, and it would hide every row.
        (
            test("Status", "any_of", json!([])),
            "at least one name or id",
        ),
        (
            test("Paid", "empty", Value::Null),
            "a checkbox is compared with",
        ),
        (
            test("Goes with", "any_of", json!([made.payroll, made.entry])),
            "you can see nothing here",
        ),
        (
            test("Motto", "filled", Value::Null),
            "you can see no property",
        ),
    ] {
        let refused = make(&stage, member, made.tasks, body.clone()).await;
        let refused = refused.err().context("it was made")?;
        assert!(refused.to_string().contains(words), "{body}: {refused}");
        assert_eq!(
            refused_as::<()>(Err(refused)),
            Some(ApiErrorCode::BadRequest)
        );
    }
    let title = json!({ "field": "title", "is": "filled" });
    let many = json!({
        "name": "A",
        "filters": vec![title.clone(); 30],
        "filter_groups": [{ "filters": vec![title; 21] }],
    });
    assert_eq!(
        refused_as(make(&stage, member, made.tasks, many).await),
        Some(ApiErrorCode::BadRequest)
    );
    let guest = make(&stage, &stage.guest, made.reading, json!({ "name": "A" })).await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::Forbidden));
    stage.end().await
}

/// The owner cannot open the row that the member's filter names: they hear that something is missing, the filter lets nothing
/// more through for them, and they cannot take it away by saving what they see.
#[tokio::test]
async fn a_filter_never_names_what_its_reader_cannot_open() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner) = (&stage.made, &stage.owner);
    let filter = json!([{ "property": "Goes with", "is": "any_of", "value": [made.payroll] }]);
    let view = json!({ "name": "With payroll", "filters": filter });
    let view = make(&stage, &stage.member, made.tasks, view).await?;
    let views = found(&stage, owner, made.tasks).await?.views;
    let seen = views
        .iter()
        .find(|it| it.id == view.id)
        .context("it is there")?;
    assert!(seen.in_part);
    let json = serde_json::to_string(seen)?;
    assert!(!json.contains(&made.payroll.0.to_string()), "{json}");
    let rows = |by: &Scope| {
        let by = by.clone();
        let (stage, asked) = (
            &stage,
            serde_json::from_value(json!({ "view_id": view.id })),
        );
        async move {
            let access = stage.access(&by, stage.made.tasks).await?;
            anyhow::Ok(stage.db.search_rows(&access, &asked?).await?.count)
        }
    };
    assert_eq!((rows(&stage.member).await?, rows(owner).await?), (1, 0));
    let over = change(&stage, owner, view.id, json!({ "filters": [] })).await;
    assert_eq!(refused_as(over), Some(ApiErrorCode::Conflict));
    change(&stage, owner, view.id, json!({ "name": "Payroll" })).await?;
    assert_eq!(rows(&stage.member).await?, 1, "the filter is still there");
    stage.end().await
}

/// What a view names and is gone is left out, for everybody, and is no reason to say that something is hidden.
#[tokio::test]
async fn a_view_outlives_what_it_names() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner, member) = (&stage.made, &stage.owner, &stage.member);
    let view = make(&stage, member, made.tasks, week(&stage)).await?;
    stage
        .db
        .delete_option(owner, (made.status, made.doing))
        .await?;
    stage
        .db
        .delete_option(owner, (made.status, made.waiting))
        .await?;
    for property in [made.due, made.estimate, made.ticked] {
        stage.db.delete_property(owner, property).await?;
    }
    let views = found(&stage, member, made.tasks).await?.views;
    let left = views
        .iter()
        .find(|it| it.id == view.id)
        .context("it is there")?;
    assert_eq!((left.date_property, left.in_part), (None, false));
    assert_eq!(
        (left.layout, left.missing),
        (ViewLayout::Table, Some(MissingInView::DateProperty))
    );
    assert_eq!(
        (
            left.filters.len(),
            left.sorts.len(),
            left.column_order.len(),
            left.widths.len()
        ),
        (1, 1, 1, 1)
    );
    stage.db.restore_property(owner, made.due).await?;
    let views = found(&stage, member, made.tasks).await?.views;
    let left = views
        .iter()
        .find(|it| it.id == view.id)
        .context("it is there")?;
    assert_eq!(
        (left.date_property, left.filters.len()),
        (Some(made.due), 2)
    );
    stage.end().await
}

/// A calendar whose date is gone looks like a table. Whoever makes it one has changed it all the same: everybody else is told, and
/// has another version of it to go on from.
#[tokio::test]
async fn a_view_that_only_looks_the_same_is_another_one() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner, member) = (&stage.made, &stage.owner, &stage.member);
    let view = make(&stage, member, made.tasks, week(&stage)).await?;
    stage.db.delete_property(owner, made.due).await?;
    let mut signals = stage.db.signals();
    let to_table = || json!({ "layout": "table", "expected_version": view.version });
    let changed = change(&stage, owner, view.id, to_table()).await?;
    assert_ne!(changed.view.version, view.version);
    assert_eq!(
        (changed.view.layout, changed.view.missing),
        (ViewLayout::Table, None)
    );
    assert_eq!(changed.was, None, "it looks as it did before");
    assert!(signals.try_recv().is_ok(), "the others are told");
    let late = change(&stage, member, view.id, to_table()).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::ValueChanged));
    let again = change(&stage, owner, view.id, json!({ "layout": "table" })).await?;
    assert_eq!(again.view.version, changed.view.version);
    assert!(signals.try_recv().is_err(), "nothing was changed");
    stage.end().await
}

#[tokio::test]
async fn a_database_keeps_one_view_and_has_fifty_at_most() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    stage
        .db
        .delete_view(member, (made.tasks, made.board))
        .await?;
    stage
        .db
        .delete_view(member, (made.tasks, made.board))
        .await?;
    // The view of another database is not there.
    stage
        .db
        .delete_view(member, (made.tasks, made.shelf))
        .await?;
    assert_eq!(found(&stage, member, made.reading).await?.views.len(), 1);
    let last = stage.db.delete_view(member, (made.tasks, made.table)).await;
    assert_eq!(refused_as(last), Some(ApiErrorCode::Conflict));
    for n in 1..50 {
        make(
            &stage,
            member,
            made.tasks,
            json!({ "name": format!("V{n}") }),
        )
        .await?;
    }
    let one_more = make(&stage, member, made.tasks, json!({ "name": "V50" })).await;
    assert_eq!(refused_as(one_more), Some(ApiErrorCode::Conflict));
    let strange = change(&stage, member, made.shelf, json!({ "name": "A" })).await;
    assert_eq!(refused_as(strange), Some(ApiErrorCode::NotFound));
    stage.end().await
}

/// What `zettel verify` finds: a setup that no version has written, and a database that has lost its views.
#[tokio::test]
async fn a_view_that_cannot_be_read_is_found() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let look = async || -> Result<_> {
        let mut walk = zettel_db::Walk::through_all();
        let (mut looked_at, mut damaged) = (0, Vec::new());
        while let Some(part) = stage.db.inspect_databases(&mut walk, 2).await? {
            looked_at += part.looked_at;
            damaged.extend(part.damaged.into_iter().map(|it| (it.page, it.view)));
        }
        Ok((looked_at, damaged))
    };
    assert_eq!(look().await?, (3, Vec::new()));
    let broken = "UPDATE database_views SET setup = '{\"layout\": \"cloud\"}' WHERE id = $1::uuid";
    stage
        .test_db
        .run(broken, &[&made.board.0.to_string()])
        .await?;
    let lost = "DELETE FROM database_views WHERE id = $1::uuid";
    stage.test_db.run(lost, &[&made.book.0.to_string()]).await?;
    let mut expected = vec![(made.tasks, Some(made.board)), (made.ledger, None)];
    expected.sort();
    let (looked_at, mut damaged) = look().await?;
    damaged.sort();
    assert_eq!((looked_at, damaged), (3, expected));
    stage.end().await
}
