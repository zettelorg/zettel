//! The door that other tests hold something at, and the look at who waits for a lock: what the tests of two
//! things at once stand on.

use anyhow::Result;
use zettel_test_support::TestDb;

/// Comes to the door and says so once it is through.
const COME: &str = "DO $$ BEGIN PERFORM wait_at_door(); INSERT INTO through VALUES (1); END $$";

async fn through(db: &TestDb) -> Result<usize> {
    Ok(db.texts("SELECT n::text FROM through", &[]).await?.len())
}

async fn with_a_door() -> Result<TestDb> {
    let db = TestDb::new().await?;
    db.install_door().await?;
    db.run("CREATE TABLE through (n INT)", &[]).await?;
    Ok(db)
}

#[tokio::test]
async fn an_open_door_holds_nobody() -> Result<()> {
    let db = with_a_door().await?;
    db.run(COME, &[]).await?;
    db.shut_door().await?;
    db.open_door().await?;
    db.run(COME, &[]).await?;
    assert_eq!(through(&db).await?, 2);
    db.close().await
}

/// A server gives up a wait for a lock after a few seconds. Here it would after a thousandth of one.
#[tokio::test]
async fn whoever_comes_to_a_shut_door_stays_until_it_is_opened() -> Result<()> {
    let db = with_a_door().await?;
    db.shut_door().await?;
    let mut comer = db.pool().acquire().await?;
    sqlx::query("SET lock_timeout = '1ms'")
        .execute(&mut *comer)
        .await?;
    let (came, seen) = tokio::join!(sqlx::query(COME).execute(&mut *comer), async {
        db.until_at_door(1).await?;
        let before = through(&db).await?;
        db.open_door().await?;
        anyhow::Ok(before)
    });
    came?;
    drop(comer);
    assert_eq!(seen?, 0, "somebody went through a shut door");
    assert_eq!(through(&db).await?, 1);
    db.close().await
}

/// A test that holds one statement at the door waits for another to come to a lock. If the first counted as the
/// second, that wait would be over before anybody came.
#[tokio::test]
async fn whoever_waits_at_the_door_waits_for_no_lock_and_the_other_way_round() -> Result<()> {
    let db = with_a_door().await?;
    db.shut_door().await?;
    let mut holder = db.pool().begin().await?;
    sqlx::query("LOCK TABLE through IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *holder)
        .await?;
    let at_the_door = sqlx::query("SELECT wait_at_door()").execute(db.pool());
    let at_the_lock = sqlx::query("INSERT INTO through VALUES (2)").execute(db.pool());
    let looked = async {
        db.until_at_door(1).await?;
        db.until_waiting(1).await?;
        let seen = (db.at_the_door().await?, db.at_a_lock().await?);
        db.open_door().await?;
        holder.commit().await?;
        anyhow::Ok(seen)
    };
    let (door, lock, seen) = tokio::join!(at_the_door, at_the_lock, looked);
    door?;
    lock?;
    assert_eq!(seen?, (1, 1));
    db.close().await
}
