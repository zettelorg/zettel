//! What somebody is told while the database is busy, full, or gone for a moment.

use anyhow::{Result, ensure};
use axum::http::{Method, header};
use serde_json::json;
use zettel_api::{ApiErrorCode, StorageState, TreePage};
use zettel_db::Db;
use zettel_db::body::Started;
use zettel_server::collab::WriterDb;
use zettel_server::{AppState, Collab, Cpu, Memory};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::support::{Answer, App, config};

fn says_when(answer: &Answer) -> Result<()> {
    ensure!(answer.refused_as()? == (503, ApiErrorCode::Unavailable));
    ensure!(answer.headers[header::RETRY_AFTER] == "2", "{answer:?}");
    let message = answer.error()?.message;
    ensure!(message.contains("try again in a few seconds"), "{message}");
    Ok(())
}

/// Some slow questions must not cut everybody off from the only server there is.
#[tokio::test]
async fn a_server_that_is_only_busy_is_ready() -> Result<()> {
    let db = TestDb::new().await?;
    let started = zettel_db::body::start(&db.url()).await?;
    let Started {
        db: own,
        lock,
        writer,
    } = started;
    let cpu = Cpu::default();
    let store = WriterDb::new(own.clone(), writer);
    let collab = Collab::new(store, cpu, Memory::from_mib(1024));
    let few = Db::from_pool(db.pool().clone());
    let app = App::with_state(AppState::new(few, config()).with_collab(collab.clone()));
    let mut busy = Vec::new();
    for _ in 0..db.pool().options().get_max_connections() {
        busy.push(db.pool().acquire().await?);
    }
    let ready = app.get("/api/ready").await?;
    assert_eq!(ready.status, 200, "{ready:?}");
    // The connection of the lock does not answer either, so it is more than that.
    collab.set_storage(StorageState::Degraded);
    says_when(&app.get("/api/ready").await?)?;
    drop(busy);
    let ready = app.get("/api/ready").await?;
    assert_eq!(ready.status, 200, "{ready:?}");
    collab.stop().await;
    own.close().await;
    drop(lock);
    db.close().await
}

/// Nobody reads the pages until the door opens.
const HOLD: &str = "DO $$ BEGIN
                      LOCK TABLE pages IN ACCESS EXCLUSIVE MODE;
                      PERFORM wait_at_door();
                    END $$";

/// Ends the sessions of those who wait for that, as Postgres does with everybody when it is stopped.
const END: &str = "SELECT pg_terminate_backend(pid)::text FROM pg_stat_activity
                    WHERE datname = current_database() AND wait_event_type = 'Lock' AND query NOT LIKE '%wait_at_door%'";

#[tokio::test]
async fn what_postgres_went_away_in_the_middle_of_is_read_again() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    PageWorld::create(&db, &world.a).await?;
    let app = App::apart(&db).await?;
    db.shut_door().await?;
    let uri = format!("/api/workspaces/{}/tree", world.a.id.0);
    let read = app.call(Method::GET, &uri).cookie(&world.a.owner).send();
    let read = async {
        db.until_at_door(1).await?;
        read.await
    };
    let ended = async {
        db.until_at_door(1).await?;
        db.until_waiting(1).await?;
        let ended = db.texts(END, &[]).await?;
        ensure!(!ended.is_empty(), "nobody was reading");
        // It asks again, and waits as before.
        db.until_waiting(1).await?;
        db.open_door().await
    };
    let (held, read, ended) = tokio::join!(db.run(HOLD, &[]), read, ended);
    held?;
    ended?;
    let read = read?;
    assert_eq!(read.status, 200, "{read:?}");
    assert!(!read.json::<TreePage>()?.pages.is_empty());
    app.settled().await;
    db.close().await
}

/// Nothing is wrong with the request, and nobody has to report a bug.
#[tokio::test]
async fn a_full_disk_is_no_bug() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let app = App::new(&db);
    for sql in [
        "CREATE FUNCTION full_disk() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'could not extend file: No space left on device' USING ERRCODE = 'disk_full'; END $$",
        "CREATE TRIGGER full_disk BEFORE INSERT ON pages FOR EACH ROW EXECUTE FUNCTION full_disk()",
    ] {
        db.run(sql, &[]).await?;
    }
    let uri = format!("/api/workspaces/{}/pages", world.a.id.0);
    let below = json!({ "in": "page", "page_id": pages.root });
    let new = json!({ "parent": below, "order": { "to": "last" }, "title": "Too much" });
    let make = app.call(Method::POST, &uri).cookie(&world.a.owner);
    says_when(&make.json(new.to_string()).send().await?)?;
    db.close().await
}
