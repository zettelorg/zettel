//! The options of a select: their names, their order, and what becomes of them on pages.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    AccessLevel, ApiErrorCode, ChangedOption, Grantee, ListPlace, OptionEdit, OptionId, ParentRef,
    PropertyId, PropertyOption,
};
use zettel_db::{DbError, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::Tree;

use super::{Stage, set};
use crate::support::refused_as;
use crate::tree::support::announced;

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
) -> Result<ChangedOption, DbError> {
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

/// What it was called, how it looked and where it stood, in one request that puts all of it back.
#[tokio::test]
async fn a_change_of_an_option_is_undone_with_its_answer() -> Result<()> {
    let stage = Stage::new().await?;
    let option = (stage.made.status, stage.made.waiting);
    let new = json!({ "name": "Later", "color": "green", "position": "first" });
    let changed = change(&stage, option, new).await?;
    assert_eq!(names(&stage).await?, ["Later", "Doing", "Finished"]);
    let was = serde_json::to_value(changed.was.context("it was another one")?)?;
    let back = change(&stage, option, was.clone()).await?;
    assert_eq!(back.color, zettel_api::BlockColor::Amber);
    assert_eq!(names(&stage).await?, ["Doing", "Waiting", "Finished"]);
    assert_eq!(change(&stage, option, was.clone()).await?.was, None);
    change(&stage, option, json!({ "color": "rose" })).await?;
    let late = change(&stage, option, was).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::ValueChanged));
    stage.end().await
}

/// It is on every page again that had it, but for one that somebody has given another option since.
#[tokio::test]
async fn a_deleted_option_comes_back_to_its_pages() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member, owner) = (&stage.made, &stage.member, &stage.owner);
    let (doing, garden) = ((made.status, made.doing), (made.kind, made.garden));
    let both = set(json!({ "Status": "Doing" }))?;
    stage
        .db
        .change_page_values(member, made.beds, &both)
        .await?;
    for option in [doing, garden] {
        stage.db.delete_option(owner, option).await?;
    }
    assert!(stage.values(member, made.seeds).await?["Status"].is_null());
    let other = set(json!({ "Status": "Waiting" }))?;
    stage
        .db
        .change_page_values(member, made.beds, &other)
        .await?;
    let refused = stage.db.restore_option(member, doing).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    for option in [doing, garden] {
        stage.db.restore_option(owner, option).await?;
    }
    assert_eq!(names(&stage).await?, ["Waiting", "Finished", "Doing"]);
    let seeds = stage.values(member, made.seeds).await?;
    assert_eq!(seeds["Status"]["option"]["name"], "Doing");
    assert_eq!(seeds["Kind"]["options"].as_array().map(Vec::len), Some(2));
    let beds = stage.values(member, made.beds).await?;
    assert_eq!(beds["Status"]["option"]["name"], "Waiting");
    // Once more is once, and an option that nobody has deleted is not there.
    stage.db.restore_option(owner, doing).await?;
    let nowhere = stage
        .db
        .restore_option(owner, (made.status, OptionId::generate()))
        .await;
    assert_eq!(refused_as(nowhere), Some(ApiErrorCode::NotFound));

    make(&stage, member, made.status, json!({ "name": "scrapped" })).await?;
    let taken = stage.db.restore_option(owner, (made.status, made.scrapped));
    assert_eq!(refused_as(taken.await), Some(ApiErrorCode::Conflict));
    stage.end().await
}

#[tokio::test]
async fn nothing_is_left_of_an_option_after_thirty_days() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner) = (&stage.made, &stage.owner);
    stage
        .db
        .delete_option(owner, (made.status, made.doing))
        .await?;
    let late =
        "UPDATE deleted_options SET deleted_at = now() - interval '30 days' WHERE id = $1::uuid";
    let scrapped = made.scrapped.0.to_string();
    stage.test_db.run(late, &[&scrapped]).await?;
    let refused = stage.db.restore_option(owner, (made.status, made.scrapped));
    assert_eq!(refused_as(refused.await), Some(ApiErrorCode::NotFound));
    stage.db.clean_up().await;
    let left = "SELECT o.name || ' ' || count(p) FROM deleted_options o
                  LEFT JOIN deleted_option_pages p ON p.option_id = o.id
                 WHERE o.property_id = (SELECT id FROM properties WHERE name = 'Status') GROUP BY o.name";
    assert_eq!(stage.stored(left).await?, ["Doing 2"]);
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

/// Somebody can read a page with the option, and know of its property by that page alone.
#[tokio::test]
async fn whoever_reads_a_page_that_loses_an_option_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let top = ParentRef::Space {
        space_id: stage.pages.team.id,
    };
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let page = tree.page(top, "By itself").await?;
    let list = tree.restrict(page).await?;
    let alone = Grantee::User {
        user_id: stage.world.a.member.id,
    };
    tree.grant(list, alone, AccessLevel::Edit).await?;
    let values = set(json!({ "Priority": [made.high] }))?;
    stage.db.change_page_values(member, page, &values).await?;
    let mut signals = stage.db.signals();
    stage
        .db
        .delete_option(&stage.owner, (made.priority, made.high))
        .await?;
    let told = announced(&mut signals)?;
    let is_told = told.iter().any(|signal| {
        matches!(signal, WorkspaceSignal::PropertiesChanged { lists, .. } if lists.contains(&list))
    });
    assert!(is_told, "{told:?}");
    stage.end().await
}
