//! Holds the server up in the middle of something, at the statement that a test is about.

use std::future::Future;

use anyhow::Result;
use zettel_e2e::Stage;

const INSTALL: [&str; 3] = [
    "CREATE TABLE gate (place TEXT, passes INT)",
    "CREATE SEQUENCE gate_hits MINVALUE 0 START 0",
    // The numbers of a sequence stay when the transaction is undone. A trigger that says `changes` has the rows
    // of its statement as `changed`, and a statement without any is nobody here.
    "CREATE FUNCTION wait_at_gate() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
       IF TG_ARGV[0] = 'changes' THEN
         IF NOT EXISTS (SELECT 1 FROM changed) THEN
           RETURN NULL;
         END IF;
       END IF;
       IF EXISTS (SELECT 1 FROM gate WHERE TG_TABLE_NAME || ' ' || TG_OP LIKE place)
          AND nextval('gate_hits') >= (SELECT passes FROM gate) THEN
         PERFORM wait_at_door();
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
    // A server that looks for work says `UPDATE imports` as well, whenever it likes and mostly for nothing: after
    // its last step, every few seconds, and when it starts. Counted, such a look would take the place of the
    // statement that a test means, and the one held up would be another, such as the end of an upload that the
    // test waits for.
    "CREATE TRIGGER gate AFTER UPDATE ON imports REFERENCING NEW TABLE AS changed FOR EACH STATEMENT
       EXECUTE FUNCTION wait_at_gate('changes')",
];

/// Every table, for a test whose moment is a number of statements, whatever they are.
///
/// Each in a transaction of its own: `CREATE TRIGGER` locks its table until the end of that, and the server is at work
/// meanwhile. Whoever kept the locks of some tables and waited for the next would have a deadlock with it.
const EVERYWHERE: &str = "DO $$ DECLARE name text; BEGIN
    FOR name IN SELECT tablename FROM pg_tables WHERE schemaname = 'public' AND tablename <> 'gate' LOOP
      EXECUTE format('CREATE TRIGGER gate AFTER INSERT OR UPDATE OR DELETE ON %I FOR EACH STATEMENT
                        EXECUTE FUNCTION wait_at_gate()', name);
      COMMIT;
    END LOOP; END $$";

/// The gate at the tables of an import. At `imports` only a statement that changes a row comes to it.
pub(crate) async fn install(stage: &Stage) -> Result<()> {
    stage.db.install_door().await?;
    for sql in INSTALL.into_iter().chain(TRIGGERS) {
        stage.db.run(sql, &[]).await?;
    }
    Ok(())
}

/// The gate at every table.
pub(crate) async fn install_everywhere(stage: &Stage) -> Result<()> {
    stage.db.install_door().await?;
    for sql in INSTALL.into_iter().chain([EVERYWHERE]) {
        stage.db.run(sql, &[]).await?;
    }
    Ok(())
}

/// From now on, whoever changes `place`, such as `pages INSERT`, is held up, after so many who are not. `%` is any
/// place, as in `LIKE`.
pub(crate) async fn close(stage: &Stage, place: &str, passes: u32) -> Result<()> {
    open(stage).await?;
    stage
        .db
        .run("ALTER SEQUENCE gate_hits RESTART", &[])
        .await?;
    stage.db.shut_door().await?;
    let close = "INSERT INTO gate VALUES ($1, $2::int)";
    stage.db.run(close, &[place, &passes.to_string()]).await?;
    Ok(())
}

pub(crate) async fn open(stage: &Stage) -> Result<()> {
    stage.db.run("DELETE FROM gate", &[]).await?;
    stage.db.open_door().await
}

/// Waits until the server is held up.
pub(crate) async fn is_reached(stage: &Stage) -> Result<()> {
    stage.db.until_at_door(1).await
}

/// Waits until the server is held up, and kills it there. The next one finds the gate open.
pub(crate) async fn kill_there(stage: &mut Stage) -> Result<()> {
    is_reached(stage).await?;
    kill(stage).await
}

async fn kill(stage: &mut Stage) -> Result<()> {
    stage.server.kill().await?;
    // Postgres would go on with the statement, and notice only when it has something to say.
    let end = "SELECT pg_terminate_backend(pid, 10000)::text FROM pg_stat_activity
                WHERE datname = current_database() AND backend_type = 'client backend' AND state = 'active'
                  AND pid <> pg_backend_pid()";
    stage.db.texts(end, &[]).await?;
    open(stage).await
}

/// Kills the server where it is held up. If `first` is over before anybody is held up, the server is killed then,
/// wherever it is, and this says what came of `first`.
pub(crate) async fn kill_there_or_after<T>(
    stage: &mut Stage,
    first: impl Future<Output = T> + Unpin,
) -> Result<Option<T>> {
    let came = tokio::select! {
        reached = is_reached(stage) => reached.map(|()| None)?,
        came = first => Some(came),
    };
    kill(stage).await?;
    Ok(came)
}

pub(crate) async fn next_server(stage: &mut Stage) -> Result<()> {
    stage.server = stage.server.settings().clone().start().await?;
    Ok(())
}
