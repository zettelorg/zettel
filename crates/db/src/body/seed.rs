//! Pages that begin with content.

use uuid::Uuid;
use zettel_api::{ApiErrorCode, PageId, WIRE_LIMITS};
use zettel_collab::LogSeq;
use zettel_doc::engine::Snapshot;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation_column, seq_column};
use super::json::ContentColumns;
use super::open::FIRST;
use super::projection::PROJECTOR_VERSION;
use super::{NewBody, PageContent, Writer};
use crate::codec::decode;
use crate::inbox::{Begins, store_first_mentions};
use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// How much one statement sends to the database at most, unless a single page is larger.
const MOST_AT_ONCE: usize = 8 << 20;

impl Refusal {
    /// For a page that is made with all of its text, also as a copy of one from before there was a limit.
    pub(crate) const TOO_MANY_BLOCKS: Self = Self::new(
        ApiErrorCode::PayloadTooLarge,
        "a page has at most 20,000 blocks, and one of these has more",
    );
}

/// The first content of a page, as it is stored.
#[derive(Debug)]
pub struct FirstBody {
    snapshot: Snapshot,
    columns: ContentColumns,
    text: String,
}

impl FirstBody {
    /// This takes a while for a large page.
    ///
    /// # Errors
    ///
    /// `payload_too_large` if there are more blocks than a page may have. Otherwise fails if the content cannot be
    /// written as JSON, which would be a bug.
    pub fn new(snapshot: Snapshot, content: &PageContent) -> Result<Self, DbError> {
        if content.blocks().len() > WIRE_LIMITS.page_blocks {
            return Err(Refusal::TOO_MANY_BLOCKS.into());
        }
        Ok(Self {
            snapshot,
            columns: ContentColumns::now(content)?,
            text: content.text().to_stored().to_owned(),
        })
    }

    /// What is sent to the database.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.snapshot.as_bytes().len() + self.columns.blocks.len() + self.text.len()
    }
}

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
    let first = FirstBody::new(new.snapshot.clone(), &new.content)?;
    seed_bodies(tx, writer, Begins::Brought, &[(page.page_id(), &first)]).await
}

/// The same for many pages that were made in this transaction. All of them have to be there already, or links
/// between them would be left out. `text` says whether whoever is mentioned there is told of it.
pub(crate) async fn seed_bodies(
    tx: &mut WorkspaceTx,
    writer: &Writer,
    text: Begins,
    bodies: &[(PageId, &FirstBody)],
) -> Result<(), DbError> {
    if bodies.is_empty() {
        return Ok(());
    }
    writer.hold(tx.conn()).await?;
    let mut rest = bodies;
    while !rest.is_empty() {
        let mut bytes = 0;
        let fits = rest.iter().take_while(|(_, body)| {
            bytes += body.bytes();
            bytes <= MOST_AT_ONCE
        });
        let (now, later) = rest.split_at(fits.count().max(1));
        store_documents(tx, writer, now).await?;
        store_first_content(tx, writer, now).await?;
        rest = later;
    }
    store_first_links(tx, bodies).await?;
    let mentions = bodies
        .iter()
        .map(|(page, body)| (*page, &body.columns.mentions));
    store_first_mentions(tx, text, mentions).await
}

async fn store_documents(
    tx: &mut WorkspaceTx,
    writer: &Writer,
    bodies: &[(PageId, &FirstBody)],
) -> Result<(), DbError> {
    let snapshots = bodies.iter().map(|(_, body)| body.snapshot.as_bytes());
    sqlx::query(
        "INSERT INTO page_doc (workspace_id, page_id, snapshot, snapshot_writer, schema_version)
         SELECT $1, body.page_id, body.snapshot, $4, $5
           FROM unnest($2::uuid[], $3::bytea[]) AS body (page_id, snapshot)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids(bodies))
    .bind(snapshots.collect::<Vec<_>>())
    .bind(writer.epoch().0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// The projection, of the state before the first entry of the first document.
async fn store_first_content(
    tx: &mut WorkspaceTx,
    writer: &Writer,
    bodies: &[(PageId, &FirstBody)],
) -> Result<(), DbError> {
    let blocks = bodies.iter().map(|(_, body)| body.columns.blocks.as_str());
    let texts = bodies.iter().map(|(_, body)| body.text.as_str());
    // Each page has a list of its own, which one array for all of them cannot hold.
    let web_links = bodies.iter().flat_map(|(page, body)| {
        let links = body.columns.web_links.iter();
        links.map(|link| (page.0, link.as_slice()))
    });
    let (linking, web_links): (Vec<Uuid>, Vec<&[u8]>) = web_links.unzip();
    sqlx::query(
        "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version,
                                      blocks, search_text, web_links)
         SELECT $1, body.page_id, $7, $8, $2, $3, body.blocks::jsonb, body.search_text,
                COALESCE((SELECT array_agg(link.key) FROM unnest($9::uuid[], $10::bytea[]) AS link (page_id, key)
                           WHERE link.page_id = body.page_id), '{}')
           FROM unnest($4::uuid[], $5::text[], $6::text[]) AS body (page_id, blocks, search_text)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(writer.epoch().0)
    .bind(PROJECTOR_VERSION)
    .bind(ids(bodies))
    .bind(blocks.collect::<Vec<_>>())
    .bind(texts.collect::<Vec<_>>())
    .bind(generation_column(FIRST)?)
    .bind(seq_column(LogSeq::START))
    .bind(linking)
    .bind(web_links)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Nobody deletes a page meanwhile, because the transaction has the lock of the workspace.
async fn store_first_links(
    tx: &mut WorkspaceTx,
    bodies: &[(PageId, &FirstBody)],
) -> Result<(), DbError> {
    let links = bodies.iter().flat_map(|(page, body)| {
        let targets = body.columns.links.iter();
        targets.map(|target| (page.0, *target))
    });
    let (sources, targets): (Vec<Uuid>, Vec<Uuid>) = links.unzip();
    if sources.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO page_link (workspace_id, source_page_id, target_page_id)
         SELECT $1, link.source, target.id
           FROM unnest($2::uuid[], $3::uuid[]) AS link (source, target)
           JOIN pages target ON target.workspace_id = $1 AND target.id = link.target",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(sources)
    .bind(targets)
    .execute(tx.conn())
    .await?;
    Ok(())
}

fn ids(bodies: &[(PageId, &FirstBody)]) -> Vec<Uuid> {
    bodies.iter().map(|(page, _)| page.0).collect()
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use zettel_api::{AccessLevel, Block, BlockContent};
    use zettel_doc::blocks::seed;
    use zettel_test_support::fixtures::{PageWorld, World, paragraph};
    use zettel_test_support::{TestDb, open_page};

    use super::*;
    use crate::body::{Opened, PageContent, Within, start};
    use crate::write::tests::scope;

    /// Whoever makes a page with all of its text goes past the room, which would say so.
    #[test]
    fn a_page_does_not_begin_with_more_blocks_than_it_may_have() {
        let first = |count| {
            let snapshot = seed(&[]).unwrap();
            let blocks = vec![Block::new(BlockContent::Divider); count];
            FirstBody::new(snapshot, &PageContent::new(blocks))
        };
        assert!(first(WIRE_LIMITS.page_blocks).is_ok());
        let refused = first(WIRE_LIMITS.page_blocks + 1);
        let is_said =
            matches!(refused, Err(DbError::Refused(why)) if why == Refusal::TOO_MANY_BLOCKS);
        assert!(is_said);
    }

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
        let projected = db
            .projected_body(&body, usize::MAX)
            .await?
            .and_then(Within::whole)
            .context("projected")?;
        assert_eq!(projected.blocks().await?, new.content.blocks());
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
