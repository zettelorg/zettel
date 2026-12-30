//! Every change of the tree is made again when Postgres undoes it because of what others were doing.

use anyhow::Result;
use zettel_api::{
    AccessChangeConsent, IconOrNone, NewPlace, PageEdit, PageMove, PageRestore, SubpageCopy,
};
use zettel_test_support::TestDb;

use super::support::{Stage, below, new};
use crate::support::copy_pages;

/// The next statement that changes pages fails like one that is in a deadlock, and the ones after it work.
/// A sequence, because that is not undone with the transaction.
async fn fail_once(db: &TestDb) -> Result<()> {
    for sql in [
        "DROP SEQUENCE IF EXISTS tries",
        "CREATE SEQUENCE tries",
        "CREATE OR REPLACE FUNCTION fail_once() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF nextval('tries') = 1 THEN RAISE EXCEPTION 'x' USING ERRCODE = '40P01'; END IF;
             RETURN NULL;
         END $$",
        "CREATE OR REPLACE TRIGGER fail_once AFTER INSERT OR UPDATE OR DELETE ON pages
             FOR EACH STATEMENT EXECUTE FUNCTION fail_once()",
    ] {
        sqlx::query(sql).execute(db.pool()).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_change_that_a_deadlock_undid_is_made_again() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner, test_db) = (&stage.db, &stage.pages, &stage.owner, &stage.test_db);
    let tried = async |what: &str| {
        let failed: bool = sqlx::query_scalar("SELECT last_value > 1 FROM tries")
            .fetch_one(test_db.pool())
            .await?;
        assert!(failed, "{what}: nothing failed, so nothing is shown");
        fail_once(test_db).await
    };
    fail_once(test_db).await?;
    let made = new(NewPlace::last_in(below(pages.root)), "New")?;
    db.create_page(owner, &made).await?;
    tried("create").await?;
    let no_icon = PageEdit::of_icon(IconOrNone::NONE);
    db.edit_page(owner, pages.child, &no_icon).await?;
    tried("edit").await?;
    let to = PageMove {
        place: NewPlace::first_in(pages.team.top()),
        access_change: AccessChangeConsent::Ask,
    };
    db.move_page(owner, pages.child, &to).await?;
    tried("move").await?;
    copy_pages(db, owner, pages.child, SubpageCopy::None).await?;
    tried("duplicate").await?;
    db.trash_page(owner, pages.child).await?;
    tried("trash").await?;
    db.restore_page(owner, pages.child, &PageRestore::Original)
        .await?;
    tried("restore").await?;
    db.delete_page(owner, pages.trashed).await?;
    tried("delete").await?;
    stage.close().await
}
