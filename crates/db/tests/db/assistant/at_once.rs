//! Two things about one connection at the same moment: an admin of the server changes it, and a workspace goes
//! elsewhere, or a check of it ends. Whoever comes first is held at a door in the middle of their statement, until
//! the other one waits for them.

use anyhow::Result;
use zettel_api::{AiChoice, AiConnectionId, AiModel, AiReach, AiTools};
use zettel_db::assistant::{NewKey, SealedKey, StoredConnection};
use zettel_db::{Db, InstanceAdmin};
use zettel_test_support::TestDb;

use super::{CLOUD, HOME, Wish, admin_of_the_server, log, model};
use crate::support::{scope, world};

/// Whoever has changed a row of `$table` stays at the door, before anybody else can see it.
macro_rules! hold_after_update {
    ($table:literal) => {
        concat!(
            "DO $do$ BEGIN
               CREATE FUNCTION stay() RETURNS trigger LANGUAGE plpgsql
                 AS $$ BEGIN PERFORM wait_at_door(); RETURN NULL; END $$;
               CREATE TRIGGER stay AFTER UPDATE ON ",
            $table,
            " FOR EACH ROW EXECUTE FUNCTION stay();
             END $do$"
        )
    };
}

/// Both of them, the second from the moment at which the first is at the door. Nobody gets through before the
/// second one waits for the first.
async fn one_in_the_middle_of_the_other<A, B>(
    test_db: &TestDb,
    first: impl Future<Output = Result<A, zettel_db::DbError>>,
    second: impl Future<Output = Result<B, zettel_db::DbError>>,
) -> Result<(A, B)> {
    let (first, second) = (Box::pin(first), Box::pin(second));
    test_db.shut_door().await?;
    let second = async {
        test_db.until_at_door(1).await?;
        anyhow::Ok(second.await?)
    };
    let opened = async {
        test_db.until_at_door(1).await?;
        test_db.until_waiting(1).await?;
        test_db.open_door().await
    };
    let first = async { anyhow::Ok(first.await?) };
    let (first, second, ()) = tokio::try_join!(first, second, opened)?;
    Ok((first, second))
}

#[tokio::test]
async fn a_workspace_that_is_going_elsewhere_has_lost_nothing_with_its_old_connection() -> Result<()>
{
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let (first, second) = (AiConnectionId::generate(), AiConnectionId::generate());
    let wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    let other = Wish::at(HOME, AiReach::MadeByAdmins)?;
    for (id, wish) in [(first, &wish), (second, &other)] {
        db.add_ai_connection(&root, id, wish.with(NewKey::None))
            .await?;
    }
    let in_a = scope(&db, &world.a.admin, world.a.id).await?;
    let choice = |connection_id| {
        anyhow::Ok(AiChoice {
            connection_id,
            model: model("large")?,
        })
    };
    let (old, new) = (choice(first)?, choice(second)?);
    db.choose_assistant(&in_a, Some(&old)).await?;
    test_db.install_door().await?;
    test_db
        .run(hold_after_update!("ai_workspaces"), &[])
        .await?;

    // The model that the workspace has goes, and then the connection.
    let mut without = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    without.models.remove(0);
    let changed = Box::pin(db.change_ai_connection(&root, first, without.with(NewKey::None)));
    let chosen = Box::pin(db.choose_assistant(&in_a, Some(&new)));
    one_in_the_middle_of_the_other(&test_db, chosen, changed).await?;
    let used = db.assistant(&in_a).await?.map(|used| used.choice);
    assert_eq!(used, Some(new.clone()));

    db.change_ai_connection(&root, first, wish.with(NewKey::None))
        .await?;
    db.choose_assistant(&in_a, Some(&old)).await?;
    let deleted = Box::pin(db.delete_ai_connection(&root, first));
    let chosen = Box::pin(db.choose_assistant(&in_a, Some(&new)));
    one_in_the_middle_of_the_other(&test_db, chosen, deleted).await?;
    let used = db.assistant(&in_a).await?.map(|used| used.choice);
    assert_eq!(used, Some(new));

    // All that there is to say is what its admin chose, four times.
    let said = log(&test_db, "workspace").await?;
    let on = |line: &String| line.starts_with("assistant_switched_on ");
    assert!(said.len() == 4 && said.iter().all(on), "{said:?}");
    test_db.close().await
}

/// A connection that was checked, and what the check has found out.
async fn checked(db: &Db, root: &InstanceAdmin) -> Result<(StoredConnection, [AiModel; 1])> {
    let wish = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    let key = SealedKey::new(vec![1; 60]);
    let wanted = wish.with(NewKey::Sealed(&key));
    let added = db.add_ai_connection(root, AiConnectionId::generate(), wanted);
    let found = AiModel {
        name: model("large")?,
        tools: AiTools::Yes,
        context_tokens: Some(200_000),
    };
    Ok((added.await?, [found]))
}

async fn is_noted(db: &Db, root: &InstanceAdmin, id: AiConnectionId) -> Result<bool> {
    let stored = db.ai_connection(root, id).await?;
    Ok(stored.models.iter().any(|it| it.tools != AiTools::Unknown))
}

#[tokio::test]
async fn a_check_that_ends_while_its_connection_changes_notes_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let (old, found) = checked(&db, &root).await?;
    test_db.install_door().await?;
    test_db
        .run(hold_after_update!("ai_connections"), &[])
        .await?;
    let elsewhere = Wish::at(HOME, AiReach::MadeByAdmins)?;
    let changed = Box::pin(db.change_ai_connection(&root, old.id, elsewhere.with(NewKey::None)));
    let noted = Box::pin(db.note_ai_models(&root, &old, &found));
    let (_, is_about_it) = one_in_the_middle_of_the_other(&test_db, changed, noted).await?;
    assert!(!is_about_it);
    assert!(!is_noted(&db, &root, old.id).await?);
    test_db.close().await
}

#[tokio::test]
async fn what_a_check_was_about_to_note_goes_with_the_connection_that_it_was_about() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let (old, found) = checked(&db, &root).await?;
    test_db.install_door().await?;
    test_db.run(hold_after_update!("ai_models"), &[]).await?;
    let elsewhere = Wish::at(HOME, AiReach::MadeByAdmins)?;
    let noted = Box::pin(db.note_ai_models(&root, &old, &found));
    let changed = Box::pin(db.change_ai_connection(&root, old.id, elsewhere.with(NewKey::None)));
    let (is_about_it, _) = one_in_the_middle_of_the_other(&test_db, noted, changed).await?;
    assert!(is_about_it);
    assert!(!is_noted(&db, &root, old.id).await?);
    test_db.close().await
}
