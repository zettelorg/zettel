use anyhow::Result;

use tokio::task::JoinSet;
use zettel_test_support::until;

use super::super::Lane;
use super::super::places::MOST_LEFT_BEHIND;
use super::super::tests::{Trigger, mark, next, on_commit, rename, scope, workspace_name, world};
use super::*;
use crate::Committed;
use crate::connect::connect;
use crate::once::Unnamed;

async fn place(db: &Db) -> Result<Place> {
    let limit = Duration::from_secs(5);
    Ok(db.places.enter(Lane::Bodies, None)?.place(limit).await?)
}

/// What Postgres says of a transaction that has ended in this way.
async fn fate_of(
    db: &Db,
    end: impl AsyncFnOnce(Transaction<'static, Postgres>) -> Result<()>,
) -> Result<(Fate, Fate)> {
    let mut tx = db.pool.begin().await?;
    sqlx::query("CREATE TABLE something (n INT)")
        .execute(&mut *tx)
        .await?;
    let Leaves::Changes(number) = say_the_last(&mut tx).await? else {
        anyhow::bail!("it has changed something");
    };
    let before = fate(db, &number).await;
    end(tx).await?;
    Ok((before, fate(db, &number).await))
}

#[tokio::test]
async fn what_became_of_a_transaction_is_known_by_its_number() -> Result<()> {
    let (test_db, _, db) = world().await?;
    let undone = fate_of(&db, async |tx| Ok(tx.rollback().await?)).await?;
    assert_eq!(undone, (Fate::Open, Fate::Over));
    let stored = fate_of(&db, async |tx| Ok(tx.commit().await?)).await?;
    assert_eq!(stored, (Fate::Open, Fate::Over));
    // The server was replaced by one that has not come so far: nothing is waited for that never comes.
    let unknown = TxNumber((u64::MAX / 2).to_string());
    assert_eq!(fate(&db, &unknown).await, Fate::Over);
    let long_ago = TxNumber("3".to_owned());
    assert_eq!(fate(&db, &long_ago).await, Fate::Over);
    test_db.close().await
}

#[tokio::test]
async fn whoever_has_changed_nothing_leaves_nothing_behind() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut read = db.pool.begin_with("BEGIN READ ONLY").await?;
    sqlx::query("SELECT 1 FROM workspaces")
        .execute(&mut *read)
        .await?;
    assert_eq!(say_the_last(&mut read).await?, Leaves::Nothing);
    read.commit().await?;
    // A lock is something that others wait for.
    let mut locked = db.write_as_invitee(world.a.id, Unnamed::Machine).await?;
    let leaves = say_the_last(locked.conn()).await?;
    assert_ne!(leaves, Leaves::Nothing);
    drop(locked);
    test_db.close().await
}

/// Postgres would commit it all the same, undo it, and call that a success.
#[tokio::test]
async fn a_transaction_in_which_something_failed_is_not_committed() -> Result<()> {
    let (test_db, _, db) = world().await?;
    let mut tx = db.pool.begin().await?;
    let wrong = sqlx::query("SELECT 1 / 0").execute(&mut *tx).await;
    assert!(wrong.is_err());
    assert!(Ready::make(tx, place(&db).await?).await.is_err());
    test_db.close().await
}

/// A `COMMIT` that waits for the copies of the database takes as long as it takes. If Postgres gave up waiting, it would
/// say that all is well.
#[tokio::test]
async fn postgres_does_not_give_up_a_commit_for_its_time() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    on_commit(&test_db, Trigger::Held).await?;
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Everywhere").await?;
    tx.signal(mark(1));
    // Less than whoever waits for the answer has.
    sqlx::query("SET LOCAL statement_timeout = '500ms'")
        .execute(tx.conn())
        .await?;
    let mut signals = db.signals();
    let answer = tx.commit().await;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(test_db.at_the_door().await?, 1, "it was given up");
    test_db.open_door().await?;
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(workspace_name(&db, world.a.id).await?, "Everywhere");
    test_db.close().await
}

/// Postgres goes on waiting for its copies with a session for each of them, although nobody waits for it any more. There
/// must be some left for whoever reads.
#[tokio::test]
async fn few_sessions_are_left_behind_and_reading_goes_on() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let options = test_db.pool().connect_options();
    let db = Db::from_pool(connect((*options).clone(), 6).await?);
    on_commit(&test_db, Trigger::Held).await?;
    for sql in [
        "CREATE TABLE held (n INT)",
        "CREATE CONSTRAINT TRIGGER held AFTER INSERT ON held
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION on_commit()",
    ] {
        test_db.run(sql, &[]).await?;
    }
    let (workspace, most) = (world.a.id, MOST_LEFT_BEHIND.min(8));
    let mut writing = JoinSet::new();
    for _ in 0..most {
        let db = db.clone();
        writing.spawn(async move {
            let mut tx = db.write_apart(workspace).await?;
            sqlx::query("INSERT INTO held VALUES (1)")
                .execute(tx.conn())
                .await?;
            tx.commit().await
        });
    }
    while let Some(written) = writing.join_next().await {
        let written = written?;
        assert!(
            matches!(written, Err(DbError::OutcomeUnknown(_))),
            "{written:?}"
        );
    }
    assert!(db.holds_back_saves());
    let held_back = db.write_apart(workspace).await.map(drop);
    assert!(
        matches!(held_back, Err(DbError::Unavailable(_))),
        "{held_back:?}"
    );
    assert_eq!(test_db.at_the_door().await?, most);
    // Whoever reads, and what people ask for, has connections still.
    db.ping().await?;
    let owner = scope(&db, &world.a.owner, workspace).await?;
    drop(db.write_in(&owner).await?);

    test_db.open_door().await?;
    until("all of them are settled", async || {
        Ok(!db.holds_back_saves())
    })
    .await?;
    db.write_apart(workspace).await?.commit().await?;
    db.close().await;
    test_db.close().await
}
