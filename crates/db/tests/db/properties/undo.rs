//! What somebody took away they can put back, whatever has become of their access since, and nothing else by that way.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangedValues, NewColumn, PageId, ParentRef, PartOf, SaidValue};
use zettel_db::{DbError, Scope};
use zettel_test_support::fixtures::Tree;

use super::{Stage, edits, set};
use crate::support::{begun, refused_as};

/// A database that the guest edits, with somebody and a page on its one row.
async fn stage() -> Result<(Stage, PageId)> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let edits = "UPDATE access_grants SET level = 30 WHERE access_list_id = $1::uuid AND user_id = $2::uuid";
    let list = stage.pages.extended_list.0.to_string();
    let guest = stage.world.a.guest.id.0.to_string();
    stage.test_db.run(edits, &[&list, &guest]).await?;
    let below = ParentRef::Page {
        page_id: stage.pages.extended,
    };
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let source = tree.page(below, "Source").await?;
    for column in [
        json!({ "name": "Who", "kind": "person" }),
        json!({ "name": "Goes with", "kind": "relation" }),
    ] {
        let column: NewColumn = serde_json::from_value(column)?;
        let column = column.try_into()?;
        stage
            .db
            .add_column(&stage.member, made.reading, &column)
            .await?;
    }
    let values = json!({ "Who": [stage.world.a.admin.id], "Goes with": [source] });
    stage
        .db
        .change_page_values(&stage.member, made.novel, &set(values)?)
        .await?;
    Ok((stage, source))
}

/// `was` as a request.
async fn send_back(
    stage: &Stage,
    by: &Scope,
    page: PageId,
    changed: &ChangedValues,
) -> Result<Result<ChangedValues, DbError>> {
    let was = serde_json::to_value(changed.was.as_ref().context("it was changed")?)?;
    Ok(stage.db.change_page_values(by, page, &edits(was)?).await)
}

fn nothing() -> Value {
    json!({ "Who": "", "Goes with": "" })
}

/// They know neither who is in the workspace, nor any page but these.
#[tokio::test]
async fn a_guest_puts_back_the_people_and_pages_that_they_took_away() -> Result<()> {
    let (stage, source) = stage().await?;
    let (made, guest) = (&stage.made, &stage.guest);
    let changed = stage
        .db
        .change_page_values(guest, made.novel, &set(nothing())?)
        .await?;
    // Meanwhile somebody puts the page in the trash that the relation led to.
    stage.db.trash_page(&stage.member, source).await?;
    send_back(&stage, guest, made.novel, &changed).await??;
    let back = stage.values(guest, made.novel).await?;
    assert_eq!(back["Who"]["people"][0]["display_name"], "admin-a");
    assert_eq!(back["Goes with"]["pages"][0]["id"], json!(source));

    // Anybody else is as unknown to them as somebody who does not exist, and so are those on another page.
    let refused = async |page: PageId, id: Value| {
        let said = set(json!({ "Who": [id] }))?;
        let refused = stage.db.change_page_values(guest, page, &said).await;
        let words = refused.as_ref().err().map(ToString::to_string);
        assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));
        words.context("it was accepted")
    };
    let owner = json!(stage.world.a.owner.id);
    let nobody = json!(zettel_api::UserId::generate());
    let words = refused(made.novel, owner.clone()).await?;
    let of_nobody = refused(made.novel, nobody.clone()).await?;
    assert_eq!(
        words.replace(owner.as_str().unwrap(), ""),
        of_nobody.replace(nobody.as_str().unwrap(), "")
    );
    stage.end().await
}

/// An option that is gone does no harm where it was expected, or is to go. One that somebody wants is refused.
#[tokio::test]
async fn an_option_that_is_gone_can_still_be_said() -> Result<()> {
    let (stage, _) = stage().await?;
    let (made, member) = (&stage.made, &stage.member);
    stage
        .db
        .delete_option(&stage.owner, (made.kind, made.garden))
        .await?;
    let change = async |body: Value| {
        let edits = edits(body)?;
        let changed = stage.db.change_page_values(member, made.seeds, &edits);
        anyhow::Ok(changed.await)
    };
    change(json!({ "remove": { "Kind": [made.garden, "House"] } })).await??;
    let late = json!({ "values": { "Kind": "House" }, "expected": { "Kind": [made.garden] } });
    assert_eq!(
        refused_as(change(late).await?),
        Some(ApiErrorCode::ValueChanged)
    );
    let wanted = change(json!({ "add": { "Kind": [made.garden] } })).await?;
    assert_eq!(refused_as(wanted), Some(ApiErrorCode::BadRequest));
    // An id is never the name of a new tag.
    let no_tag = json!({ "add": { "Tags": [zettel_api::TagId::generate()] } });
    assert_eq!(
        refused_as(change(no_tag).await?),
        Some(ApiErrorCode::BadRequest)
    );
    stage.end().await
}

/// A changed value is an edit of its page, and a tag is none.
#[tokio::test]
async fn whoever_changes_a_value_has_edited_the_page() -> Result<()> {
    let (stage, _) = stage().await?;
    let made = &stage.made;
    let old = "UPDATE pages SET updated_at = '2026-01-01T00:00:00Z', edited_by = NULL";
    stage.test_db.run(old, &[]).await?;
    let node = async || {
        let access = stage.access(&stage.member, made.seeds).await?;
        anyhow::Ok(stage.db.page(&access).await?)
    };
    let before = node().await?;
    let tag = edits(json!({ "add": { "Tags": "Spring" } }))?;
    stage
        .db
        .change_page_values(&stage.member, made.seeds, &tag)
        .await?;
    let same = set(json!({ "Status": "Doing" }))?;
    stage
        .db
        .change_page_values(&stage.member, made.seeds, &same)
        .await?;
    assert_eq!(node().await?.updated_at, before.updated_at);
    let program = begun(
        &stage.test_db,
        &stage.db,
        (&stage.world.a, &stage.world.a.member),
        "change_page_properties",
    )
    .await?;
    let other = set(json!({ "Status": "Waiting", "Goes with": "" }))?;
    let changed = stage
        .db
        .change_page_values(&program, made.seeds, &other)
        .await?;
    let after = node().await?;
    assert!(after.updated_at > before.updated_at);
    let editor = after.edited_by.context("somebody has edited it")?;
    assert_eq!(editor.person.user_id, stage.world.a.member.id);
    assert!(editor.through.is_some());

    // The line about the program has what it replaced, for as long as its owner can open the page.
    let line = async || {
        let lines = stage.db.token_activity(&stage.member, PartOf::default());
        let mut lines = lines.await?.items;
        anyhow::Ok(lines.pop().context("one line")?.values_were)
    };
    let were = line().await?.context("it has replaced something")?;
    let was = changed.was.context("it was changed")?;
    assert_eq!(were.rows, [zettel_api::RowValues::undo(made.seeds, was)]);
    let rows = were.read()?;
    stage
        .db
        .change_rows(&stage.member, made.tasks, &rows)
        .await?;
    Tree::new(&stage.test_db, &stage.world.a)
        .restrict(made.seeds)
        .await?;
    assert_eq!(line().await?, None);
    stage.end().await
}

/// Somebody who has left the workspace, and a page in the trash, come back with what they were taken out of.
#[tokio::test]
async fn what_has_gone_since_is_put_back_all_the_same() -> Result<()> {
    let (stage, _) = stage().await?;
    let (made, member) = (&stage.made, &stage.member);
    let values = set(json!({ "Goes with": [made.beds] }))?;
    stage
        .db
        .change_page_values(member, made.novel, &values)
        .await?;
    let changed = stage
        .db
        .change_page_values(member, made.novel, &set(nothing())?)
        .await?;
    stage.db.trash_page(member, made.beds).await?;
    let left = "DELETE FROM memberships WHERE user_id = $1::uuid";
    let admin = stage.world.a.admin.id.0.to_string();
    stage.test_db.run(left, &[&admin]).await?;
    send_back(&stage, member, made.novel, &changed).await??;
    let stored =
        "SELECT count(*)::text FROM property_values v JOIN properties p ON p.id = v.property_id
                   WHERE p.type IN ('person', 'relation') AND v.page_id = $1::uuid";
    let stored = stage
        .test_db
        .texts(stored, &[&made.novel.0.to_string()])
        .await?;
    assert_eq!(stored, [Some("2".to_owned())]);
    stage.end().await
}

/// Whoever does not see what a cell has can bring it over the limit of a request. What a program does to such a cell is told all the
/// same, without what was there: nobody could send that back.
#[tokio::test]
async fn a_cell_with_more_than_a_request_can_say_breaks_no_list() -> Result<()> {
    let (stage, source) = stage().await?;
    let made = &stage.made;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let top = ParentRef::Space {
        space_id: stage.pages.team.id,
    };
    let mut hidden = Vec::new();
    for n in 0..SaidValue::MAX_IN_A_CELL {
        hidden.push(tree.page(top, &format!("Hidden {n}")).await?);
    }
    let change = async |by: &Scope, body: Value| {
        let edits = edits(body)?;
        anyhow::Ok(stage.db.change_page_values(by, made.novel, &edits).await?)
    };
    let all = json!({ "values": { "Goes with": hidden } });
    change(&stage.member, all).await?;
    let one_more = json!({ "add": { "Goes with": [source] } });
    change(&stage.guest, one_more).await?;
    let owner = (&stage.world.a, &stage.world.a.member);
    let program = begun(&stage.test_db, &stage.db, owner, "change_page_properties").await?;
    change(&program, json!({ "values": { "Goes with": "" } })).await?;
    let lines = stage
        .db
        .token_activity(&stage.member, PartOf::default())
        .await?;
    let [line] = &lines.items[..] else {
        panic!("one line: {lines:?}");
    };
    assert_eq!(line.values_were, None);
    stage.end().await
}
