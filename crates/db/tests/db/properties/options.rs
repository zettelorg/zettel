//! The options of a select: their names, their order, and what becomes of them on pages.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ListPlace, OptionEdit, OptionId, PropertyId, PropertyOption};
use zettel_db::{DbError, Scope};

use super::Stage;
use crate::support::refused_as;

async fn make(
    stage: &Stage,
    by: &Scope,
    property: PropertyId,
    body: Value,
) -> Result<PropertyOption, DbError> {
    let new: zettel_api::NewOption = serde_json::from_value(body).unwrap();
    let to = ListPlace::read(new.position, new.after_option_id).unwrap();
    let to = to.unwrap_or(ListPlace::Last);
    stage.db.create_option(by, property, (&new, to)).await
}

async fn change(
    stage: &Stage,
    option: (PropertyId, OptionId),
    body: Value,
) -> Result<PropertyOption, DbError> {
    let change: zettel_api::ChangeOption = serde_json::from_value(body).unwrap();
    let edit = OptionEdit::try_from(change).unwrap();
    stage.db.change_option(&stage.member, option, &edit).await
}

/// The options of `Status` as the member finds them.
async fn names(stage: &Stage) -> Result<Vec<String>> {
    let access = stage.access(&stage.member, stage.made.tasks).await?;
    let columns = stage.db.database(&access).await?.columns;
    let status = columns.into_iter().find(|it| it.id == stage.made.status);
    let options = status
        .context("it is there")?
        .options
        .context("it is a select")?;
    Ok(options.into_iter().map(|it| it.name.into()).collect())
}

#[tokio::test]
async fn options_are_in_the_order_that_people_give_them() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let after = json!({ "name": "Blocked", "color": "rose", "after_option_id": made.doing });
    let blocked = make(&stage, member, made.status, after).await?;
    make(
        &stage,
        member,
        made.status,
        json!({ "name": "New", "position": "first" }),
    )
    .await?;
    assert_eq!(
        names(&stage).await?,
        ["New", "Doing", "Blocked", "Waiting", "Finished"]
    );
    change(
        &stage,
        (made.status, blocked.id),
        json!({ "position": "last", "name": "Stuck" }),
    )
    .await?;
    change(
        &stage,
        (made.status, made.doing),
        json!({ "color": "green" }),
    )
    .await?;
    assert_eq!(
        names(&stage).await?,
        ["New", "Doing", "Waiting", "Finished", "Stuck"]
    );
    // In one gap again and again, until there is no room and all get new places.
    for n in 0..80 {
        let next = json!({ "name": format!("N{n}"), "after_option_id": made.doing });
        make(&stage, member, made.status, next).await?;
    }
    let all = names(&stage).await?;
    assert_eq!(
        (all[1].as_str(), all[2].as_str(), all[81].as_str()),
        ("Doing", "N79", "N0")
    );
    assert_eq!(all.len(), 85);
    stage.end().await
}

#[tokio::test]
async fn an_option_that_cannot_be_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    for (property, body, code) in [
        (
            made.status,
            json!({ "name": "DOING" }),
            ApiErrorCode::Conflict,
        ),
        // The option of another property, and one that is nowhere.
        (
            made.status,
            json!({ "name": "A", "after_option_id": made.high }),
            ApiErrorCode::BadRequest,
        ),
        (
            made.status,
            json!({ "name": "A", "after_option_id": OptionId::generate() }),
            ApiErrorCode::BadRequest,
        ),
        (
            made.estimate,
            json!({ "name": "A" }),
            ApiErrorCode::BadRequest,
        ),
        (made.amount, json!({ "name": "A" }), ApiErrorCode::NotFound),
    ] {
        let refused = make(&stage, member, property, body.clone()).await;
        assert_eq!(refused_as(refused), Some(code), "{body}");
    }
    let of_another = change(&stage, (made.status, made.high), json!({ "name": "A" })).await;
    assert_eq!(refused_as(of_another), Some(ApiErrorCode::NotFound));
    let taken = change(
        &stage,
        (made.status, made.doing),
        json!({ "name": "waiting" }),
    )
    .await;
    assert_eq!(refused_as(taken), Some(ApiErrorCode::Conflict));
    change(
        &stage,
        (made.status, made.doing),
        json!({ "name": "doing" }),
    )
    .await?;
    stage.end().await
}

/// It goes off every page, and a view that asked for it alone asks for nothing.
#[tokio::test]
async fn a_deleted_option_leaves_nothing_behind() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let refused = stage
        .db
        .delete_option(&stage.member, (made.status, made.doing))
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    // By way of a property that it is not of, nothing happens.
    stage
        .db
        .delete_option(&stage.owner, (made.priority, made.doing))
        .await?;
    assert_eq!(names(&stage).await?.len(), 3);
    stage
        .db
        .delete_option(&stage.owner, (made.status, made.doing))
        .await?;
    stage
        .db
        .delete_option(&stage.owner, (made.status, made.doing))
        .await?;
    assert_eq!(names(&stage).await?, ["Waiting", "Finished"]);
    let left = "SELECT count(*)::text FROM property_values v
                 WHERE v.option_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM property_options o WHERE o.id = v.option_id)";
    assert_eq!(stage.stored(left).await?, ["0"]);
    let values = stage.values(&stage.member, made.seeds).await?;
    assert!(values["Status"].is_null());
    stage.end().await
}
