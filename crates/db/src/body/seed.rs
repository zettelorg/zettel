//! Pages that begin with content.

use zettel_collab::{LogEntry, LogSeq, Position};
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::json::ContentColumns;
use super::open::FIRST;
use super::projection::store_content;
use super::{BodyRef, NewBody, Writer};
use crate::DbError;
use crate::codec::decode;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

/// Stores the first document of a page that was made in the same transaction, with its projection and its
/// links to pages that are there. The page announces itself.
///
/// # Errors
///
/// Fails if a query fails, the page is of another transaction or has a document already, or `writer` is not
/// the newest.
pub async fn seed_body(
    tx: &mut WorkspaceTx,
    writer: &Writer,
    page: &LivePage,
    new: &NewBody,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let body = BodyRef {
        workspace: tx.scope().workspace_id(),
        page: page.page_id(),
    };
    let start = LogEntry {
        seq: LogSeq::START,
        writer: writer.epoch(),
    };
    writer.hold(tx.conn()).await?;
    sqlx::query(
        "INSERT INTO page_doc (workspace_id, page_id, snapshot, snapshot_writer, schema_version)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(new.snapshot.as_bytes())
    .bind(start.writer.0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .execute(tx.conn())
    .await?;
    let columns = ContentColumns::now(&new.content)?;
    let at = Position::new(FIRST, start);
    store_content(tx.conn(), (&body, at), &new.content, columns).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use zettel_api::{AccessLevel, Block, BlockContent};
    use zettel_doc::blocks::seed;
    use zettel_test_support::fixtures::{PageWorld, World, paragraph};
    use zettel_test_support::{TestDb, open_page};

    use super::*;
    use crate::body::{Opened, PageContent, start};
    use crate::write::tests::scope;

    #[tokio::test]
    async fn a_page_begins_with_content_and_is_settled() -> Result<()> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let started = start(&test_db.url()).await?;
        let (db, writer) = (&started.db, &started.writer);
        let owner = scope(db, &world.a.owner, world.a.id).await?;
        let blocks = vec![
            paragraph("Imported"),
            Block::new(BlockContent::PageLink {
                page_id: pages.child,
            }),
        ];
        let new = NewBody {
            snapshot: seed(&blocks)?,
            content: PageContent::new(blocks),
        };

        let mut undone = db.write_in(&owner).await?;
        let page = undone.live_page(pages.root, AccessLevel::Edit).await?;
        seed_body(&mut undone, writer, &page, &new).await?;
        drop(undone);
        let mut tx = db.write_in(&owner).await?;
        let elsewhere = seed_body(&mut tx, writer, &page, &new).await;
        assert!(
            elsewhere.is_err(),
            "the page was read in another transaction"
        );
        let page = tx.live_page(pages.root, AccessLevel::Edit).await?;
        seed_body(&mut tx, writer, &page, &new).await?;
        tx.commit().await?;

        let body = db.page_access(&owner, pages.root, AccessLevel::View);
        let body = body.await?.body();
        let Opened::Body(read) = db.read_body(&body).await? else {
            anyhow::bail!("not whole");
        };
        assert_eq!(open_page::lines(&read.content)?, ["Imported"]);
        assert_eq!(read.last.writer, writer.epoch());
        let projected = db.projected_body(&body).await?.context("projected")?;
        assert_eq!(projected.blocks, new.content.blocks());
        assert!(db.bodies_behind(None, 10).await?.is_empty());
        let links = "SELECT target_page_id::text FROM page_link";
        let links = test_db.texts(links, &[]).await?;
        assert_eq!(links, [Some(pages.child.0.to_string())]);

        let mut tx = db.write_in(&owner).await?;
        let page = tx.live_page(pages.root, AccessLevel::Edit).await?;
        let twice = seed_body(&mut tx, writer, &page, &new).await;
        assert!(matches!(twice, Err(DbError::Internal(_))), "{twice:?}");
        drop(tx);
        test_db
            .run("UPDATE server_writer SET epoch = uuidv7()", &[])
            .await?;
        let mut tx = db.write_in(&owner).await?;
        let page = tx.live_page(pages.child, AccessLevel::Edit).await?;
        let refused = seed_body(&mut tx, writer, &page, &new).await;
        let Err(refused) = refused else {
            anyhow::bail!("an old server has written");
        };
        assert!(refused.is_caused_by::<crate::body::Fenced>(), "{refused:?}");
        drop(tx);
        db.close().await;
        test_db.close().await
    }
}
