//! Making, changing, deleting and restoring properties, and who may.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, AuditAction, ChangedProperty, PartOf, Property, PropertyHome, PropertyId,
    PropertyList, TokenScope,
};
use zettel_db::{DbError, Scope};

use super::{Stage, set};
use crate::support::{program, refused_as};

async fn make(stage: &Stage, by: &Scope, body: Value) -> Result<Property, DbError> {
    let new: zettel_api::NewProperty = serde_json::from_value(body).unwrap();
    stage.db.create_property(by, &new.try_into().unwrap()).await
}

fn names(list: &PropertyList) -> Vec<&str> {
    list.items.iter().map(|it| it.name.as_str()).collect()
}

async fn change(
    stage: &Stage,
    by: &Scope,
    id: PropertyId,
    body: Value,
) -> Result<ChangedProperty, DbError> {
    let change = serde_json::from_value(body).unwrap();
    stage.db.change_property(by, id, &change).await
}

#[tokio::test]
async fn a_property_is_made_with_its_options_and_has_a_name_of_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    let status =
        json!({ "name": " Stage ", "kind": "select", "options": ["To do", "Doing", "Done"] });
    let status = make(&stage, &stage.member, status).await?;
    assert_eq!(status.name.as_str(), "Stage");
    assert_eq!(status.home, PropertyHome::Workspace);
    let options: Vec<_> = status
        .options
        .iter()
        .flatten()
        .map(|it| it.name.as_str())
        .collect();
    assert_eq!(options, ["To do", "Doing", "Done"]);
    let to_tasks = json!({ "name": "Of", "kind": "relation", "relates_to": stage.made.tasks });
    let relation = make(&stage, &stage.member, to_tasks).await?;
    assert_eq!(relation.relates_to, Some(stage.made.tasks));
    assert_eq!(
        names(&stage.db.properties(&stage.member).await?),
        ["Motto", "Of", "Priority", "Stage"]
    );
    for (body, code) in [
        (
            json!({ "name": "STÁGE", "kind": "text" }),
            ApiErrorCode::Conflict,
        ),
        (
            json!({ "name": "tags", "kind": "text" }),
            ApiErrorCode::Conflict,
        ),
        // It is no database, and that is one which the member cannot open.
        (
            json!({ "name": "A", "kind": "relation", "relates_to": stage.pages.root }),
            ApiErrorCode::BadRequest,
        ),
        (
            json!({ "name": "A", "kind": "relation", "relates_to": stage.made.ledger }),
            ApiErrorCode::BadRequest,
        ),
    ] {
        let refused = make(&stage, &stage.member, body.clone()).await;
        assert_eq!(refused_as(refused), Some(code), "{body}");
    }
    // A column of a database may be called as a property of the workspace is, and is not among those.
    let guest = make(&stage, &stage.guest, json!({ "name": "B", "kind": "text" })).await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::Forbidden));
    stage.end().await
}

/// A guest, and a program for one space, know what a page that they read has a value of.
#[tokio::test]
async fn who_knows_what_there_is() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let of_guest = stage.db.properties(&stage.guest).await?;
    assert_eq!(names(&of_guest), ["Priority"]);
    assert_eq!(of_guest.items[0].home, PropertyHome::NotTold);
    let secret = a.space_token(
        &stage.test_db,
        &a.member,
        TokenScope::Read,
        stage.pages.team.id,
    );
    let confined = program(&stage.db, a, secret.await?).await?;
    assert_eq!(names(&stage.db.properties(&confined).await?), ["Priority"]);
    assert_eq!(
        names(&stage.db.properties(&stage.member).await?),
        ["Motto", "Priority"]
    );
    stage.end().await
}

/// Who may change and delete a property, of the workspace and of a database. Whoever does not know of one hears the same as
/// about one that is not there.
#[tokio::test]
async fn who_may_do_what_goes_by_the_home_of_a_property() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let nowhere = PropertyId::generate();
    let Stage {
        owner,
        admin,
        member,
        guest,
        ..
    } = &stage;
    for (who, by, id, code) in [
        ("a member of the workspace's", member, made.priority, None),
        ("a member of a column", member, made.status, None),
        (
            "a guest who knows it",
            guest,
            made.priority,
            Some(ApiErrorCode::Forbidden),
        ),
        (
            "a guest who reads its database",
            guest,
            made.genre,
            Some(ApiErrorCode::Forbidden),
        ),
        (
            "a guest who does not know it",
            guest,
            made.unused,
            Some(ApiErrorCode::NotFound),
        ),
        (
            "a member who cannot open its database",
            member,
            made.amount,
            Some(ApiErrorCode::NotFound),
        ),
        (
            "nobody at all",
            owner,
            nowhere,
            Some(ApiErrorCode::NotFound),
        ),
        (
            "one that was deleted",
            owner,
            made.removed,
            Some(ApiErrorCode::NotFound),
        ),
    ] {
        let name = json!({ "name": format!("New {}", id.0.simple()) });
        let changed = change(&stage, by, id, name).await;
        assert_eq!(refused_as(changed), code, "{who}");
    }
    let offers = json!({ "relates_to": made.reading });
    let changed = change(&stage, member, made.related, offers.clone()).await?;
    assert_eq!(changed.relates_to, Some(made.reading));
    let none = change(&stage, member, made.related, json!({ "relates_to": "" })).await?;
    assert_eq!(none.relates_to, None);
    let wrong = change(&stage, member, made.status, offers).await;
    assert_eq!(refused_as(wrong), Some(ApiErrorCode::BadRequest));

    // One that they do not know is none to them.
    for (who, by, id, code) in [
        (
            "a member",
            member,
            made.priority,
            Some(ApiErrorCode::Forbidden),
        ),
        (
            "a member who edits the database",
            member,
            made.status,
            Some(ApiErrorCode::Forbidden),
        ),
        (
            "a member who cannot open its database",
            member,
            made.amount,
            Some(ApiErrorCode::NotFound),
        ),
        (
            "nobody at all",
            owner,
            nowhere,
            Some(ApiErrorCode::NotFound),
        ),
    ] {
        let deleted = stage.db.delete_property(by, id).await;
        assert_eq!(refused_as(deleted), code, "{who}");
    }
    let there = "SELECT count(*)::text FROM properties WHERE deleted_at IS NULL";
    let before = stage.stored(there).await?;
    stage.db.delete_property(admin, made.priority).await?;
    stage.db.delete_property(admin, made.amount).await?;
    let gone = |count: &str| anyhow::Ok(count.parse::<usize>()?);
    assert_eq!(gone(&stage.stored(there).await?[0])? + 2, gone(&before[0])?);
    stage.end().await
}

/// While it can be brought back nobody sees anything of it, and then it is as it was, but at the end of the columns.
#[tokio::test]
async fn a_deleted_property_comes_back_with_its_values() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        owner,
        member,
        made,
        ..
    } = &stage;
    let before = stage.values(member, made.seeds).await?;
    stage.db.delete_property(owner, made.status).await?;
    let again = stage.db.delete_property(owner, made.status).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    let without = stage.values(member, made.seeds).await?;
    assert!(without.get("Status").is_none());
    let database = stage
        .db
        .database(&stage.access(owner, made.tasks).await?)
        .await?;
    let deleted: Vec<_> = database.deleted.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(deleted, ["Status", "Aisle"]);
    // The board has nothing to be in groups by, and is there.
    let board = database.views.iter().find(|view| view.id == made.board);
    assert_eq!(board.context("the board")?.group_by, None);
    // Whoever may not bring it back is not told of it.
    let of_member = stage
        .db
        .database(&stage.access(member, made.tasks).await?)
        .await?;
    assert_eq!(of_member.deleted, []);
    let refused = stage.db.restore_property(member, made.status).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));

    let restored = stage.db.restore_property(owner, made.status).await?;
    assert_eq!(restored.id, made.status);
    assert_eq!(stage.values(member, made.seeds).await?, before);
    let database = stage
        .db
        .database(&stage.access(owner, made.tasks).await?)
        .await?;
    let last = database.columns.last().context("columns")?;
    assert_eq!(last.id, made.status);
    let board = database.views.iter().find(|view| view.id == made.board);
    assert_eq!(board.context("the board")?.group_by, Some(made.status));
    stage.end().await
}

/// `was` undoes a change, and nothing that somebody has made of it since.
#[tokio::test]
async fn a_change_of_a_property_is_undone_with_its_answer() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, member) = (&stage.made, &stage.member);
    let new = json!({ "name": "Belongs to", "relates_to": made.reading });
    let changed = change(&stage, member, made.related, new).await?;
    assert_eq!(changed.name.as_str(), "Belongs to");
    let was = serde_json::to_value(changed.was.context("it was another one")?)?;
    let back = change(&stage, member, made.related, was.clone()).await?;
    assert_eq!(
        (back.name.as_str(), back.relates_to),
        ("Goes with", Some(made.tasks))
    );
    // It says so twice as well as once: what is asked for is there.
    let again = change(&stage, member, made.related, was.clone()).await?;
    assert_eq!(again.was, None);
    change(&stage, member, made.related, json!({ "name": "Of" })).await?;
    let late = change(&stage, member, made.related, was).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::ValueChanged));
    stage.end().await
}

/// An admin reads who has deleted what. The name of a column is for whoever can open its database.
#[tokio::test]
async fn who_deletes_a_property_or_an_option_is_written_down() -> Result<()> {
    let stage = Stage::new().await?;
    let (made, owner, admin) = (&stage.made, &stage.owner, &stage.admin);
    stage.db.delete_property(owner, made.unused).await?;
    stage
        .db
        .delete_option(owner, (made.status, made.doing))
        .await?;
    stage.db.delete_property(owner, made.status).await?;
    stage.db.delete_property(admin, made.amount).await?;
    let lines = async |by: &Scope| {
        let log = stage.db.audit(by, PartOf::default()).await?.items;
        let lines = log
            .into_iter()
            .map(|line| (line.action, line.subject_name, line.detail));
        anyhow::Ok(lines.collect::<Vec<_>>())
    };
    let some = |text: &str| Some(text.to_owned());
    let (tasks, ledger) = (some("Tasks"), some("Ledger"));
    let mut expected = vec![
        (AuditAction::PropertyDeleted, ledger, some("Amount")),
        (AuditAction::PropertyDeleted, tasks.clone(), some("Status")),
        (AuditAction::OptionDeleted, tasks, some("Status: Doing")),
        (AuditAction::PropertyDeleted, None, some("Motto")),
    ];
    assert_eq!(lines(admin).await?, expected);
    // The owner cannot open the ledger.
    expected[0] = (AuditAction::PropertyDeleted, None, None);
    assert_eq!(lines(owner).await?, expected);
    stage.end().await
}

#[tokio::test]
async fn a_name_that_is_taken_by_now_keeps_a_property_away() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        owner,
        member,
        made,
        ..
    } = &stage;
    stage.db.delete_property(owner, made.unused).await?;
    make(&stage, member, json!({ "name": "MOTTO", "kind": "number" })).await?;
    let refused = stage.db.restore_property(owner, made.unused).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    let listed = stage.db.properties(owner).await?;
    assert_eq!(listed.deleted.len(), 1);
    assert_eq!(stage.db.properties(member).await?.deleted, []);
    stage.end().await
}

/// After thirty days nothing is left of it: no value, no option, no row.
#[tokio::test]
async fn nothing_is_left_of_a_property_after_thirty_days() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage { owner, made, .. } = &stage;
    stage.db.delete_property(owner, made.status).await?;
    stage.db.delete_property(owner, made.priority).await?;
    let late = "UPDATE properties SET deleted_at = now() - interval '30 days' WHERE id = $1::uuid";
    stage
        .test_db
        .run(late, &[&made.status.0.to_string()])
        .await?;
    let refused = stage.db.restore_property(owner, made.status).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    stage.db.clean_up().await;
    let left = "SELECT (SELECT count(*) FROM properties WHERE id = x.id) || ' ' ||
                       (SELECT count(*) FROM property_values WHERE property_id = x.id) || ' ' ||
                       (SELECT count(*) FROM property_options WHERE property_id = x.id) || ' ' ||
                       (SELECT count(*) FROM database_columns WHERE property_id = x.id)
                  FROM (SELECT $1::uuid AS id) x";
    let left = async |id: PropertyId| stage.test_db.texts(left, &[&id.0.to_string()]).await;
    assert_eq!(left(made.status).await?, [Some("0 0 0 0".to_owned())]);
    // The other one waits for its time, with its values.
    assert_eq!(left(made.priority).await?, [Some("1 4 2 0".to_owned())]);
    stage.db.restore_property(owner, made.priority).await?;
    stage.end().await
}

/// Whoever can name a property somewhere reads it by itself. An option that was deleted is shown to whoever can bring it back.
#[tokio::test]
async fn a_property_is_read_by_whoever_knows_it() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let read = async |by: &Scope, id| stage.db.property(by, id).await;
    let status = read(&stage.owner, made.status).await?;
    assert_eq!(status.name.as_str(), "Status");
    let deleted: Vec<_> = status.deleted_options.iter().map(|it| it.id).collect();
    assert_eq!(deleted, [made.scrapped]);
    assert_eq!(read(&stage.member, made.status).await?.deleted_options, []);
    // The guest has a page with a value of the one, and reads the database of the other.
    for known in [made.priority, made.genre] {
        assert_eq!(read(&stage.guest, known).await?.id, known);
    }
    for (by, unknown) in [
        (&stage.guest, made.unused),
        (&stage.guest, made.status),
        (&stage.member, made.amount),
        (&stage.owner, made.removed),
    ] {
        let refused = read(by, unknown).await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    }
    stage.end().await
}

/// One of a database that goes for good takes its properties along, and nobody names them any more.
#[tokio::test]
async fn the_tags_are_changed_by_nobody_here() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        owner,
        member,
        made,
        ..
    } = &stage;
    let tagged = set(json!({ "Tags": "Garden" }))?;
    stage
        .db
        .change_page_values(member, made.seeds, &tagged)
        .await?;
    let tags = stage.db.properties(member).await?;
    let tags = tags.items.iter().find(|it| it.name.as_str() == "Tags");
    let tags = tags.context("there are tags now")?.id;
    let renamed = change(&stage, owner, tags, json!({ "name": "Labels" })).await;
    assert_eq!(refused_as(renamed), Some(ApiErrorCode::Conflict));
    let deleted = stage.db.delete_property(owner, tags).await;
    assert_eq!(refused_as(deleted), Some(ApiErrorCode::Conflict));
    stage.end().await
}
