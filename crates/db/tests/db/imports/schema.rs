//! What the tables of imports refuse, whatever a function that writes to them forgets.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, ImportReport, UnlinkedChoice};
use zettel_db::DbError;
use zettel_db::imports::ImportChoices;
use zettel_test_support::fixtures::{ImportWorld, Imports, PageWorld};

use crate::support::world;
use crate::tenancy::code;

/// As a function of the crate would get it.
fn as_told<T>(done: Result<T>) -> Result<Result<T, DbError>> {
    match done {
        Ok(done) => Ok(Ok(done)),
        Err(error) => Ok(Err(error.downcast::<sqlx::Error>()?.into())),
    }
}

#[tokio::test]
async fn one_import_runs_in_a_workspace_and_everybody_prepares_one() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = ImportWorld::create(&db, &world.a, &pages).await?;
    let imports = Imports::new(&db, &world.a);
    let clash = Some(ApiErrorCode::ImportRunning);

    let second = as_told(imports.ready(&world.a.member, "again.zip").await)?;
    assert_eq!(code(second), clash, "one waits for the member already");
    // Those of others are not in the way, and neither is one that is over or runs.
    imports.ready(&world.a.owner, "owner.zip").await?;
    imports.ready(&world.a.admin, "admin.zip").await?;

    let second = imports.start(made.ready, pages.child, pages.root).await;
    assert_eq!(code(as_told(second)?), clash, "one runs already");
    imports.finish(made.running).await?;
    imports.start(made.ready, pages.child, pages.root).await?;
    imports.ready(&world.a.member, "again.zip").await?;

    let elsewhere = Imports::new(&db, &world.b);
    let other = elsewhere.ready(&world.b.member, "b.zip").await?;
    elsewhere.start(other, pages.child, pages.root).await?;
    db.close().await
}

/// What the fixtures store is what the types on the wire say, and says why it is as it is.
#[tokio::test]
async fn an_import_has_what_belongs_to_its_state() -> Result<()> {
    let (db, world, _) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let made = ImportWorld::create(&db, &world.a, &pages).await?;
    let report: String = sqlx::query_scalar("SELECT report::text FROM imports WHERE id = $1")
        .bind(made.ready.0)
        .fetch_one(db.pool())
        .await?;
    let report: ImportReport = serde_json::from_str(&report)?;
    assert_eq!(
        report.notes_in_export,
        report.importable + report.skipped,
        "a note is not accounted for"
    );
    let choices: String = sqlx::query_scalar("SELECT choices::text FROM imports WHERE id = $1")
        .bind(made.running.0)
        .fetch_one(db.pool())
        .await?;
    let choices: ImportChoices = serde_json::from_str(&choices)?;
    assert_eq!(choices.unlinked_attachments, UnlinkedChoice::Leave);
    let outcome: Vec<(String, i64)> = sqlx::query_as(
        "SELECT state, count(*) FROM import_items WHERE import_id = $1 GROUP BY state ORDER BY state",
    )
    .bind(made.done.0)
    .fetch_all(db.pool())
    .await?;
    let outcome: Vec<_> = outcome.iter().map(|(is, n)| (is.as_str(), *n)).collect();
    let said = Imports::outcome();
    assert_eq!(
        outcome,
        [
            ("clone", 1),
            ("existing", said.existing.into()),
            ("failed", said.failed.into()),
            ("imported", said.imported.into()),
            ("skipped", said.skipped.into()),
        ]
    );

    for (sql, constraint) in [
        ("UPDATE imports SET report = NULL", "imports_report_check"),
        (
            "UPDATE imports SET problem = 'unsafe'",
            "imports_problem_check",
        ),
        (
            "UPDATE imports SET status = 'failed', made = CASE WHEN root_page_id IS NOT NULL THEN 0 END",
            "imports_problem_check",
        ),
        (
            "UPDATE imports SET status = 'cancelled'",
            "imports_made_check",
        ),
        ("UPDATE imports SET choices = NULL", "imports_started_check"),
        (
            "UPDATE imports SET root_page_id = NULL",
            "imports_started_check",
        ),
        (
            "UPDATE imports SET finished_at = NULL",
            "imports_finished_check",
        ),
        ("UPDATE imports SET status = 'lost'", "imports_status_check"),
        (
            "UPDATE import_items SET page_id = uuidv7() WHERE state = 'skipped'",
            "import_items_page_check",
        ),
        (
            "UPDATE import_items SET page_id = NULL WHERE state = 'pending'",
            "import_items_page_check",
        ),
        (
            "UPDATE import_items SET skip_reason = NULL",
            "import_items_skip_check",
        ),
        (
            "UPDATE import_items SET clone_of = NULL",
            "import_items_clone_check",
        ),
    ] {
        let refused = sqlx::query(sql).execute(db.pool()).await;
        let refused = refused.err().with_context(|| format!("{sql} is stored"))?;
        let refused = refused.as_database_error().and_then(|it| it.constraint());
        assert_eq!(refused, Some(constraint), "{sql}");
    }
    db.close().await
}

/// An import has the only copy of its archive.
#[tokio::test]
async fn the_archive_of_an_import_stays_as_long_as_it_needs_it() -> Result<()> {
    let (db, world, _) = world().await?;
    let imports = Imports::new(&db, &world.a);
    let import = imports.ready(&world.a.member, "notes.zip").await?;
    let archives = "SELECT id::text FROM blobs WHERE state = 'archive'";
    let gone = db.run("DELETE FROM blobs WHERE state = 'archive'", &[]);
    assert!(gone.await.is_err(), "it was deleted");
    assert_eq!(db.texts(archives, &[]).await?.len(), 1);
    let pages = PageWorld::create(&db, &world.a).await?;
    imports.start(import, pages.child, pages.root).await?;
    imports.finish(import).await?;
    assert!(db.texts(archives, &[]).await?.is_empty());
    db.close().await
}
