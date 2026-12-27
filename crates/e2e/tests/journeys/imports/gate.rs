//! Holds the server up in the middle of an import, at the statement that a test is about.

use anyhow::Result;
use zettel_e2e::{Stage, until_found};

const INSTALL: [&str; 3] = [
    "CREATE TABLE gate (place TEXT, passes INT)",
    "CREATE SEQUENCE gate_hits MINVALUE 0 START 0",
    // The numbers of a sequence stay when the transaction is undone.
    "CREATE FUNCTION wait_at_gate() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
       IF EXISTS (SELECT 1 FROM gate WHERE place = TG_TABLE_NAME || ' ' || TG_OP)
          AND nextval('gate_hits') >= (SELECT passes FROM gate) THEN
         WHILE EXISTS (SELECT 1 FROM gate) LOOP
           PERFORM pg_sleep(0.05);
         END LOOP;
       END IF;
       RETURN NULL;
     END $$",
];

const TRIGGERS: [&str; 7] = [
    "CREATE TRIGGER gate AFTER INSERT ON blobs FOR EACH STATEMENT EXECUTE FUNCTION wait_at_gate()",
    "CREATE TRIGGER gate AFTER INSERT ON blob_chunks FOR EACH STATEMENT EXECUTE FUNCTION wait_at_gate()",
    "CREATE TRIGGER gate AFTER INSERT ON pages FOR EACH STATEMENT EXECUTE FUNCTION wait_at_gate()",
    "CREATE TRIGGER gate AFTER INSERT ON files FOR EACH STATEMENT EXECUTE FUNCTION wait_at_gate()",
    "CREATE TRIGGER gate AFTER INSERT ON page_doc FOR EACH STATEMENT EXECUTE FUNCTION wait_at_gate()",
    "CREATE TRIGGER gate AFTER INSERT OR UPDATE OR DELETE ON import_items FOR EACH STATEMENT
       EXECUTE FUNCTION wait_at_gate()",
    "CREATE TRIGGER gate AFTER UPDATE ON imports FOR EACH STATEMENT EXECUTE FUNCTION wait_at_gate()",
];

/// Somebody waits there.
const WAITING: &str = "SELECT pid::text FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event = 'PgSleep'";

pub(super) async fn install(stage: &Stage) -> Result<()> {
    for sql in INSTALL.into_iter().chain(TRIGGERS) {
        stage.db.run(sql, &[]).await?;
    }
    Ok(())
}

/// From now on, whoever changes `place`, such as `pages INSERT`, is held up, after so many who are not.
pub(super) async fn close(stage: &Stage, place: &str, passes: u32) -> Result<()> {
    open(stage).await?;
    stage
        .db
        .run("ALTER SEQUENCE gate_hits RESTART", &[])
        .await?;
    let close = "INSERT INTO gate VALUES ($1, $2::int)";
    stage.db.run(close, &[place, &passes.to_string()]).await?;
    Ok(())
}

pub(super) async fn open(stage: &Stage) -> Result<()> {
    stage.db.run("DELETE FROM gate", &[]).await?;
    Ok(())
}

/// Waits until the server is held up.
pub(super) async fn is_reached(stage: &Stage) -> Result<()> {
    until_found(&stage.db, WAITING).await?;
    Ok(())
}

/// Waits until the server is held up, and kills it there. The next one finds the gate open.
pub(super) async fn kill_there(stage: &mut Stage) -> Result<()> {
    is_reached(stage).await?;
    stage.server.kill().await?;
    // Postgres would go on with the statement, and notice only when it has something to say.
    let end = "SELECT pg_terminate_backend(pid, 10000)::text FROM pg_stat_activity
                WHERE datname = current_database() AND backend_type = 'client backend' AND state = 'active'
                  AND pid <> pg_backend_pid()";
    stage.db.texts(end, &[]).await?;
    open(stage).await
}

pub(super) async fn next_server(stage: &mut Stage) -> Result<()> {
    stage.server = stage.server.settings().clone().start().await?;
    Ok(())
}
