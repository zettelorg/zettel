//! A disk that fails takes a block out of a table. `zettel verify` goes on after it, names what is lost, and says
//! what to do.

use anyhow::{Context as _, Result, ensure};
use zettel_e2e::Settings;
use zettel_test_support::fixtures::Tree;

use crate::verify::{filled, verify};

/// So many that each table which is broken here has several blocks. They have no text.
const PAGES: i32 = 400;

/// Empty documents for 100 of them, in several blocks.
const DOCUMENTS: &str = "INSERT INTO page_doc (workspace_id, page_id, schema_version)
    SELECT workspace_id, id, 1 FROM pages WHERE title LIKE 'Page %' ORDER BY id LIMIT 100";

#[tokio::test]
async fn whatever_block_is_lost_the_rest_is_looked_at_and_the_advice_is_to_keep_the_backups()
-> Result<()> {
    for (table, named) in [
        ("users", None),
        ("files", None),
        // The file is named by what refers to it, and so is the text of the pages by their documents.
        ("blobs", Some("File ")),
        ("pages", Some("Page ")),
        ("page_doc", Some("Page ")),
        ("page_doc_update", Some("Page ")),
    ] {
        let (db, world, pages, _) = filled().await?;
        let tree = Tree::new(&db, &world.a);
        tree.many(pages.root, PAGES).await?;
        db.run(DOCUMENTS, &[]).await?;
        db.run("ANALYZE", &[]).await?;
        // The one that the fixtures have broken.
        db.run(
            "UPDATE page_doc SET damage = NULL, snapshot = DEFAULT WHERE damage IS NOT NULL",
            &[],
        )
        .await?;
        db.break_block(table, 0).await?;
        let ran = verify(&Settings::new(&db.url())?, &[]).await?;
        ensure!(ran.code == 1, "{table}: {ran:?}");
        let line = format!("Table {table}: a part of it cannot be read.\n");
        assert!(ran.out.contains(&line), "{table}: {ran:?}");
        assert!(ran.out.contains("Cannot be read: 1.\n"), "{table}: {ran:?}");
        assert!(
            ran.out.contains("Keep all backups that you have"),
            "{ran:?}"
        );
        assert!(ran.out.contains("\nFiles: 1, "), "{table}: {ran:?}");
        let is_named = ran
            .out
            .lines()
            .any(|line| named.is_some_and(|named| line.starts_with(named)));
        assert_eq!(is_named, named.is_some(), "{table}: {ran:?}");
        // Only what was in that block. Postgres would like to read all of such a small table for each row.
        let named = ran.out.lines().filter(|line| line.starts_with("Page "));
        assert!(named.count() <= 60, "{table}: {ran:?}");
        db.close().await?;
    }
    Ok(())
}

/// Whatever is large is kept beside its table. Nothing but `verify` and a backup ever reads an old version of a page.
#[tokio::test]
async fn what_is_kept_beside_a_table_is_read_as_well() -> Result<()> {
    let (db, _, _, _) = filled().await?;
    for sql in [
        "UPDATE page_doc SET damage = NULL, snapshot = DEFAULT WHERE damage IS NOT NULL",
        "ALTER TABLE page_revision ALTER COLUMN title SET STORAGE EXTERNAL",
        "UPDATE page_revision SET title = repeat('An old title. ', 1000)",
    ] {
        db.run(sql, &[]).await?;
    }
    let settings = Settings::new(&db.url())?;
    let ran = verify(&settings, &[]).await?;
    ensure!(ran.code == 0, "{ran:?}");
    let beside =
        "SELECT reltoastrelid::regclass::text FROM pg_class WHERE relname = 'page_revision'";
    let beside = db.texts(beside, &[]).await?.into_iter().flatten().next();
    db.break_block(&beside.context("no such table")?, 0).await?;
    let ran = verify(&settings, &[]).await?;
    ensure!(ran.code == 1, "{ran:?}");
    let line = "Table page_revision: a part of it cannot be read.\n";
    assert!(ran.out.contains(line), "{ran:?}");
    db.close().await
}
