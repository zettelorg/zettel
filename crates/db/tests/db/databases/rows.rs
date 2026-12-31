//! Rows that are made, dragged and changed together.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ChangeRows, ChangedRows, MoveRow, NewRow, PageId, RowDraft, RowMove, RowPage,
    SearchRows,
};
use zettel_db::{DbError, Scope};

use crate::properties::Stage;
use crate::support::refused_as;

async fn make(stage: &Stage, by: &Scope, page: PageId, body: Value) -> Result<RowPage, DbError> {
    let new: NewRow = serde_json::from_value(body).unwrap();
    let draft = RowDraft::read(new, page).unwrap();
    stage.db.create_row(by, page, &draft).await
}

async fn drag(
    stage: &Stage,
    by: &Scope,
    (page, row): (PageId, PageId),
    body: Value,
) -> Result<RowPage, DbError> {
    let to: MoveRow = serde_json::from_value(body).unwrap();
    let to = RowMove::read(&to, page).unwrap();
    stage.db.move_row(by, (page, row), &to).await
}

async fn change(stage: &Stage, by: &Scope, rows: Value) -> Result<ChangedRows, DbError> {
    let rows: ChangeRows = serde_json::from_value(json!({ "rows": rows })).unwrap();
    let rows = rows.read().unwrap();
    stage.db.change_rows(by, stage.made.tasks, &rows).await
}

/// The titles of the rows in the order that people gave them by hand.
async fn by_hand(stage: &Stage, by: &Scope) -> Result<Vec<String>> {
    let access = stage.access(by, stage.made.tasks).await?;
    let rows = stage
        .db
        .search_rows(&access, &SearchRows::default())
        .await?;
    Ok(rows.items.into_iter().map(|row| row.title.into()).collect())
}

#[tokio::test]
async fn a_row_is_a_page_in_its_database_with_its_values() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let row = json!({
        "title": "Weed", "icon": "\u{1f331}", "after_page_id": made.seeds,
        "values": { "Status": "Doing", "Paid": true, "Priority": "Low" },
    });
    let row = make(&stage, member, made.tasks, row).await?;
    assert_eq!(row.parent_page_id, Some(made.tasks));
    let names: Vec<_> = row.values.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Status", "Paid", "Priority"]);
    assert_eq!(
        by_hand(&stage, member).await?,
        ["Order seeds", "Weed", "Dig the beds", "Payroll"]
    );
    let pages = "SELECT count(*)::text FROM pages";
    let before = stage.stored(pages).await?;
    for (page, body, code) in [
        (
            made.tasks,
            json!({ "title": "A", "values": { "Status": "Nowhere" } }),
            ApiErrorCode::BadRequest,
        ),
        (
            made.tasks,
            json!({ "title": "A", "after_page_id": made.novel }),
            ApiErrorCode::BadRequest,
        ),
        (
            stage.pages.child,
            json!({ "title": "A" }),
            ApiErrorCode::NotFound,
        ),
        (made.ledger, json!({ "title": "A" }), ApiErrorCode::NotFound),
    ] {
        let refused = make(&stage, member, page, body).await;
        assert_eq!(refused_as(refused), Some(code));
    }
    let guest = make(&stage, &stage.guest, made.reading, json!({ "title": "A" })).await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::Forbidden));
    assert_eq!(stage.stored(pages).await?, before);
    stage.end().await
}

/// Out of one column of a board into another one and to a place there, as one change, and back with what the answer says.
#[tokio::test]
async fn a_row_is_dragged_and_put_back() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let to = json!({ "values": { "Status": "Doing" }, "before_page_id": made.seeds });
    let moved = drag(&stage, member, (made.tasks, made.beds), to).await?;
    assert_eq!(
        by_hand(&stage, member).await?,
        ["Dig the beds", "Order seeds", "Payroll"]
    );
    assert_eq!(
        serde_json::to_value(&moved.values)?[0]["value"]["option"]["name"],
        "Doing"
    );
    let was = serde_json::to_value(moved.was)?;
    assert_eq!(was["after_page_id"], json!(made.seeds));
    let back = drag(&stage, member, (made.tasks, made.beds), was).await?;
    assert_eq!(
        by_hand(&stage, member).await?,
        ["Order seeds", "Dig the beds", "Payroll"]
    );
    let again = serde_json::to_value(back.was)?;
    assert_eq!(again["position"], "first");
    // Its place alone, and its values alone.
    let last = drag(
        &stage,
        member,
        (made.tasks, made.seeds),
        json!({ "position": "last" }),
    )
    .await?;
    assert!(last.was.is_some_and(|was| was.values.is_none()));
    let nothing = json!({ "values": { "Status": "Doing" } });
    let nothing = drag(&stage, member, (made.tasks, made.seeds), nothing).await?;
    assert_eq!(nothing.was, None);

    // Somebody has changed the group since: nothing of it happens.
    let before = by_hand(&stage, member).await?;
    let late = json!({ "values": { "Status": "Waiting" }, "expected": { "Status": "Finished" }, "position": "first" });
    let late = drag(&stage, member, (made.tasks, made.seeds), late).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::ValueChanged));
    let beside_a_stranger =
        json!({ "values": { "Status": "Waiting" }, "after_page_id": made.novel });
    let beside_a_stranger = drag(&stage, member, (made.tasks, made.seeds), beside_a_stranger).await;
    assert_eq!(
        refused_as(beside_a_stranger),
        Some(ApiErrorCode::BadRequest)
    );
    assert_eq!(by_hand(&stage, member).await?, before);
    let values = stage.values(member, made.seeds).await?;
    assert_eq!(values["Status"]["option"]["name"], "Doing");
    // A page is no row of a database that it is not directly in.
    let elsewhere = drag(
        &stage,
        member,
        (made.tasks, made.novel),
        json!({ "position": "last" }),
    )
    .await;
    assert_eq!(refused_as(elsewhere), Some(ApiErrorCode::NotFound));
    stage.end().await
}

#[tokio::test]
async fn rows_are_changed_together_or_not_at_all() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, owner) = (&stage.made, &stage.member, &stage.owner);
    let both = json!([
        { "page_id": made.beds, "values": { "Status": "Finished", "Estimate": 1 } },
        { "page_id": made.seeds, "values": { "Status": "Finished" }, "remove": { "Kind": "House" } },
    ]);
    let changed = change(&stage, member, both).await?;
    let ids: Vec<_> = changed.rows.iter().map(|row| row.id).collect();
    assert_eq!(ids, [made.beds, made.seeds]);
    let rows = changed.rows.iter().map(|row| {
        let was = row
            .was
            .as_ref()
            .map(serde_json::to_value)
            .transpose()?
            .unwrap_or_default();
        Ok(json!({ "page_id": row.id, "values": was["values"], "expected": was["expected"] }))
    });
    let back = rows.collect::<serde_json::Result<Vec<_>>>()?;
    change(&stage, member, back.into()).await?;
    let values = stage.values(member, made.beds).await?;
    assert_eq!(values["Status"]["option"]["name"], "Waiting");
    assert!(values["Estimate"].is_null());

    let stored =
        "SELECT to_jsonb(v)::text FROM property_values v ORDER BY page_id, property_id, slot";
    let before = stage.stored(stored).await?;
    let fine = json!({ "page_id": made.beds, "values": { "Status": "Doing" } });
    for (by, other, code) in [
        (
            member,
            json!({ "page_id": made.seeds, "values": { "Estimate": "3" } }),
            ApiErrorCode::BadRequest,
        ),
        (
            member,
            json!({ "page_id": made.novel, "values": { "Status": "Doing" } }),
            ApiErrorCode::NotFound,
        ),
        // Hidden from the owner, in the trash, and nowhere.
        (
            owner,
            json!({ "page_id": made.payroll, "values": { "Status": "Doing" } }),
            ApiErrorCode::NotFound,
        ),
        (
            member,
            json!({ "page_id": made.dropped, "values": { "Status": "Doing" } }),
            ApiErrorCode::PageTrashed,
        ),
        (
            member,
            json!({ "page_id": PageId::generate(), "values": { "Status": "Doing" } }),
            ApiErrorCode::NotFound,
        ),
    ] {
        let refused = change(&stage, by, json!([fine, other])).await;
        assert_eq!(refused_as(refused), Some(code), "{other}");
        assert_eq!(stage.stored(stored).await?, before);
    }
    stage.end().await
}

/// A row that was moved out keeps what it has, and is no row any more.
#[tokio::test]
async fn a_row_that_leaves_its_database_keeps_its_values() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let to = zettel_api::PageMove {
        place: zettel_api::NewPlace::last_in(zettel_api::ParentRef::Page {
            page_id: stage.pages.root,
        }),
        access_change: zettel_api::AccessChangeConsent::Accept,
    };
    stage.db.move_page(member, made.beds, &to).await?;
    assert_eq!(by_hand(&stage, member).await?, ["Order seeds", "Payroll"]);
    let values = stage.values(member, made.beds).await?;
    assert_eq!(values["Status"]["option"]["name"], "Waiting");
    assert!(
        values.get("Estimate").is_none(),
        "only what it has a value of"
    );
    stage.end().await
}
