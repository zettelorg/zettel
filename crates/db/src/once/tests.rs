//! Two transactions with one name. These are here because only this crate can hold one open.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, ChangeKey, DisplayName};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use super::{By, NamedChange};
use crate::write::WorkspaceTx;
use crate::write::tests::{Trigger, code, on_commit, rename, workspace_name, world};
use crate::{ClientInfo, Db, DbError, Scope, SecretHash, SessionPrincipal, SessionSecret};

fn named(key: ChangeKey) -> Option<NamedChange> {
    Some(NamedChange::new(key, "PATCH", "/api/somewhere", b"{}"))
}

async fn person(db: &Db, actor: &Actor, key: ChangeKey) -> Result<SessionPrincipal> {
    let secret = SessionSecret::parse(&actor.session_token).context("not a secret")?;
    let secret = SecretHash::of(&secret);
    let found = db.principal_by_session(&secret, ClientInfo::default());
    Ok(found.await?.context("not signed in")?.naming(named(key)))
}

async fn owner(db: &Db, world: &World, key: ChangeKey) -> Result<Scope> {
    let person = person(db, &world.a.owner, key).await?;
    Ok(db.enter(&person.into(), world.a.id).await?)
}

/// Another server with the same database, so that it is Postgres that makes it wait.
fn another(db: &Db) -> Db {
    Db::from_pool(db.pool.clone())
}

/// Postgres has the second one wait for what becomes of the first.
async fn waits<T: 'static>(test_db: &TestDb, tasks: &mut JoinSet<T>) -> Result<()> {
    test_db.until_waiting(1).await?;
    assert!(tasks.try_join_next().is_none(), "it did not wait");
    Ok(())
}

/// Outside any workspace there is no other lock before the name.
#[tokio::test]
async fn the_second_waits_for_the_first_and_goes_by_what_became_of_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for is_stored in [true, false] {
        let person = person(&db, &world.outsider, ChangeKey::generate()).await?;
        let first = db.write(&person).await?;
        let mut second = JoinSet::new();
        second.spawn({
            let (db, person) = (another(&db), person.clone());
            async move { db.write(&person).await.map(drop) }
        });
        waits(&test_db, &mut second).await?;
        if is_stored {
            first.commit().await?;
        } else {
            drop(first);
        }
        let answer = second.join_next().await.context("no task")??;
        let refused = answer.err().map(|error| code(&error));
        let want = is_stored.then_some(Some(ApiErrorCode::AlreadyDone));
        assert_eq!(refused, want, "stored: {is_stored}");
    }
    test_db.close().await
}

#[tokio::test]
async fn a_connection_that_dies_before_the_commit_leaves_the_name_free() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = owner(&db, &world, ChangeKey::generate()).await?;
    let mut first = db.write_in(&owner).await?;
    rename(&mut first, "Lost").await?;
    kill(&test_db, &mut first).await?;
    assert!(first.commit().await.is_err());
    let mut second = db.write_in(&owner).await?;
    rename(&mut second, "Kept").await?;
    second.commit().await?;
    assert_eq!(workspace_name(&db, world.a.id).await?, "Kept");
    test_db.close().await
}

async fn kill(test_db: &TestDb, tx: &mut WorkspaceTx) -> Result<()> {
    let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(tx.conn())
        .await?;
    let kill = sqlx::query("SELECT pg_terminate_backend($1)").bind(backend);
    kill.execute(test_db.pool()).await?;
    Ok(())
}

/// Nobody knows of the first whether it is stored. Whoever asks again finds out, once it is over.
#[tokio::test]
async fn a_commit_without_an_answer_is_done_when_somebody_asks_again() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = owner(&db, &world, ChangeKey::generate()).await?;
    on_commit(&test_db, Trigger::Held).await?;
    let mut first = db.write_in(&owner).await?;
    rename(&mut first, "Stalled").await?;
    let answer = first.commit().await;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    // Its name is stored first, so it waits for that and not only for the workspace.
    let asks = another(&db);
    let (again, waited) = tokio::join!(asks.write_in(&owner), async {
        test_db.until_waiting(1).await?;
        test_db.open_door().await
    });
    waited?;
    let again = again.err().context("it was let in")?;
    assert_eq!(code(&again), Some(ApiErrorCode::AlreadyDone), "{again:?}");
    assert_eq!(workspace_name(&db, world.a.id).await?, "Stalled");
    test_db.close().await
}

/// A transaction that Postgres undid is tried again with the same name.
#[tokio::test]
async fn another_attempt_of_the_same_request_is_not_told_that_it_is_done() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let person = person(&db, &world.outsider, ChangeKey::generate()).await?;
    let first = std::sync::atomic::AtomicBool::new(true);
    crate::write::retry(|| async {
        let mut tx = db.write(&person).await?;
        if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
            sqlx::query("DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '40P01'; END $$")
                .execute(tx.conn())
                .await?;
        }
        tx.commit().await
    })
    .await?;
    let name = DisplayName::try_from("New".to_owned())?;
    let again = db.update_profile(&person, &name).await.err();
    let again = again.context("it was done twice")?;
    assert_eq!(code(&again), Some(ApiErrorCode::AlreadyDone));
    test_db.close().await
}

/// So nobody forgets it who writes another way in by a link.
#[tokio::test]
async fn a_change_by_a_link_cannot_be_committed_before_it_says_whose_it_is() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for change in [None, named(ChangeKey::generate())] {
        let tx = db.write(By::Holder(change)).await?;
        assert!(matches!(tx.commit().await, Err(DbError::Internal(_))));
        let mut tx = db.write(By::Holder(change)).await?;
        tx.is_by(world.outsider.id).await?;
        tx.commit().await?;
    }
    test_db.close().await
}
