//! What is on pages, as the server stores it. The documents come from the engine, since nothing else can
//! make one; how they are stored is written out in SQL here, like the rest of the fixtures.

use anyhow::{Context as _, ensure};
use sha2::{Digest as _, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{
    Block, BlockContent, BodyPoint, FileId, Inline, PageId, ParentRef, UserId, VersionId,
    WorkspaceId,
};
use zettel_doc::blocks::{SearchText, read, seed, write};
use zettel_doc::engine::{ClientId, DocEngine as _, Edit, Node, NodePath, OctoEngine, Stored};
use zettel_doc::schema::{DOC_SCHEMA_VERSION, engine_config};

use super::pages::{PageWorld, Tree};
use super::world::Fixture;
use crate::TestDb;

/// The page with every kind of block that `gen` writes for the tests of the editor.
const EVERY_BLOCK: &str =
    include_str!("../../../../web/src/editor/contract/generated/rust-every-block.json");

/// The client id under which [`Bodies::log`] writes.
const CLIENT: u64 = 7;

/// Puts content on the pages of one workspace.
#[derive(Debug, Clone, Copy)]
pub struct Bodies<'a> {
    pool: &'a PgPool,
    workspace: WorkspaceId,
    author: UserId,
    /// The start of the server that wrote it.
    epoch: Uuid,
}

impl<'a> Bodies<'a> {
    /// What it writes is written by the workspace's member, on a server that started once. Everything
    /// that is made in one database is of the same start.
    ///
    /// # Errors
    ///
    /// Fails if a statement does, like everything here.
    pub async fn new(db: &'a TestDb, workspace: &Fixture) -> anyhow::Result<Self> {
        let epoch = sqlx::query_scalar(
            "INSERT INTO server_writer (epoch) VALUES (uuidv7())
             ON CONFLICT (singleton) DO UPDATE SET epoch = server_writer.epoch RETURNING epoch",
        )
        .fetch_one(db.pool())
        .await?;
        Ok(Self {
            pool: db.pool(),
            workspace: workspace.id,
            author: workspace.member.id,
            epoch,
        })
    }

    fn point(&self, seq: u32) -> BodyPoint {
        BodyPoint::new(1, seq, self.epoch)
    }

    /// Makes `blocks` the content of an empty page: one entry, in the snapshot, and all that is made from
    /// it in the background.
    ///
    /// # Errors
    ///
    /// Fails if the page has content already, or the blocks cannot be written.
    pub async fn write(&self, page: PageId, blocks: &[Block]) -> anyhow::Result<BodyPoint> {
        let snapshot = seed(blocks)?.into_bytes();
        self.store_snapshot(page, &snapshot).await?;
        self.project(page, blocks).await
    }

    /// The same with any nodes, also such as cannot be written as blocks: comments, and what this version does
    /// not know.
    ///
    /// # Errors
    ///
    /// Fails if the page has content already, or the engine does not take the nodes.
    pub async fn draw(&self, page: PageId, nodes: Vec<Node>) -> anyhow::Result<BodyPoint> {
        let mut document = OctoEngine::create(ClientId::random(), engine_config())?;
        document.edit(document.revision(), &Edit::ReplaceAll { nodes })?;
        let snapshot = document.encode_snapshot()?.into_bytes();
        self.store_snapshot(page, &snapshot).await?;
        self.project(page, &read(&document.tree()?)).await
    }

    /// The document of a page after its first entry.
    async fn store_snapshot(&self, page: PageId, snapshot: &[u8]) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO page_doc (workspace_id, page_id, snapshot, snapshot_seq, snapshot_writer,
                                   schema_version)
             VALUES ($1, $2, $3, 1, $4, $5)",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(snapshot)
        .bind(self.epoch)
        .bind(i32::try_from(DOC_SCHEMA_VERSION)?)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// The projection and a revision after the first entry of a page.
    async fn project(&self, page: PageId, blocks: &[Block]) -> anyhow::Result<BodyPoint> {
        sqlx::query(
            "WITH projected AS (
               INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer,
                                            projector_version, blocks, search_text)
               VALUES ($1, $2, 1, 1, $3, 3, $4::jsonb, $5)
             ) INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer,
                                          schema_version, cause, title, blocks, contributors)
               SELECT $1, uuidv7(), id, 1, 1, $3, $6, 'auto', title, $4::jsonb, ARRAY[$7::uuid]
                 FROM pages WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(self.epoch)
        .bind(serde_json::to_string(blocks)?)
        .bind(SearchText::of(blocks).to_stored())
        .bind(i32::try_from(DOC_SCHEMA_VERSION)?)
        .bind(self.author.0)
        .execute(self.pool)
        .await?;
        Ok(self.point(1))
    }

    /// Keeps `blocks` as a version of a page from some minutes ago, before all that [`Bodies::write`] has kept.
    ///
    /// # Errors
    ///
    /// Fails if there is no such page.
    pub async fn older_version(&self, page: PageId, blocks: &[Block]) -> anyhow::Result<VersionId> {
        let kept = sqlx::query_scalar(
            "INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer, schema_version, cause,
                                        title, blocks, contributors, created_at)
             SELECT workspace_id, uuidv7(), id, 1, 0, $3, $4, 'auto', title, $5::jsonb, ARRAY[$6::uuid],
                    now() - interval '5 minutes'
               FROM pages WHERE workspace_id = $1 AND id = $2 RETURNING id",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(self.epoch)
        .bind(i32::try_from(DOC_SCHEMA_VERSION)?)
        .bind(serde_json::to_string(blocks)?)
        .bind(self.author.0)
        .fetch_one(self.pool)
        .await?;
        Ok(VersionId(kept))
    }

    /// Types `lines` into an empty page, a paragraph and an entry for each, and nothing has been made from
    /// them yet: no snapshot, no projection and no revision.
    ///
    /// # Errors
    ///
    /// Fails if the page has content already.
    pub async fn log(&self, page: PageId, lines: &[&str]) -> anyhow::Result<BodyPoint> {
        let client = ClientId::new(CLIENT).context("a client id")?;
        let mut document = OctoEngine::create(client, engine_config())?;
        let mut updates = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let edit = Edit::Insert {
                parent: NodePath::ROOT,
                index,
                nodes: write(&[paragraph(line)])?,
            };
            updates.extend(document.edit(document.revision(), &edit)?);
        }
        sqlx::query(
            "WITH opened AS (
               INSERT INTO page_doc (workspace_id, page_id, schema_version) VALUES ($1, $2, $3)
               RETURNING workspace_id, page_id, generation
             ), joined AS (
               INSERT INTO page_doc_client (workspace_id, page_id, generation, client_id, user_id)
               SELECT workspace_id, page_id, generation, $4, $5 FROM opened
             ) INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, author_id, writer)
               SELECT workspace_id, page_id, generation, entry.seq, entry.data, $5, $6
                 FROM opened, unnest($7::bytea[]) WITH ORDINALITY AS entry (data, seq)",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(i32::try_from(DOC_SCHEMA_VERSION)?)
        .bind(i64::try_from(CLIENT)?)
        .bind(self.author.0)
        .bind(self.epoch)
        .bind(&updates)
        .execute(self.pool)
        .await?;
        Ok(self.point(updates.len().try_into()?))
    }

    /// Makes `blocks` the content of an empty page, and then breaks its document. What was made from it can
    /// still be read.
    ///
    /// # Errors
    ///
    /// Fails if the page has content already.
    pub async fn damage(&self, page: PageId, blocks: &[Block]) -> anyhow::Result<BodyPoint> {
        self.store_snapshot(page, b"no document").await?;
        sqlx::query(
            "UPDATE page_doc SET damage = 'snapshot' WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .execute(self.pool)
        .await?;
        self.project(page, blocks).await
    }

    /// The same for a page that has started over since: the broken document is the first one, which is
    /// kept, and the content is that of the second.
    ///
    /// # Errors
    ///
    /// Fails if the page has content already, or the blocks cannot be written.
    pub async fn recover(&self, page: PageId, blocks: &[Block]) -> anyhow::Result<BodyPoint> {
        self.write(page, blocks).await?;
        sqlx::query(
            "WITH kept AS (
               INSERT INTO page_doc_damaged (workspace_id, page_id, generation, snapshot, snapshot_seq,
                                             damage)
               VALUES ($1, $2, 1, 'no document', 1, 'snapshot')
             ), projected AS (
               UPDATE page_projection SET generation = 2 WHERE workspace_id = $1 AND page_id = $2
             ) UPDATE page_doc SET generation = 2 WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .execute(self.pool)
        .await?;
        Ok(BodyPoint::new(2, 1, self.epoch))
    }

    /// Puts a line at the end of a page, with a link to another page after it, in whatever state the page is:
    /// into its document if there is a whole one, and into all that was made from it, a note included. For a
    /// test that has to know the text of every page again.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn mark(&self, page: PageId, line: &str, link: PageId) -> anyhow::Result<()> {
        let mut block = paragraph(line);
        if let BlockContent::Paragraph { text } = &mut block.content {
            text.push(Inline::PageLink { page_id: link });
        }
        let doc: Option<(i32, Vec<u8>, i64, bool)> = sqlx::query_as(
            "SELECT generation, snapshot, snapshot_seq, damage IS NOT NULL FROM page_doc
              WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .fetch_optional(self.pool)
        .await?;
        let is_edited = match doc {
            None => {
                self.draw(page, write(&[block])?).await?;
                return Ok(());
            }
            Some((_, _, _, true)) => false,
            Some((generation, snapshot, seq, false)) => {
                self.type_at_the_end(page, (generation, &snapshot, seq), &block)
                    .await?;
                true
            }
        };
        sqlx::query(
            "WITH projected AS (
               UPDATE page_projection SET blocks = blocks || $3::jsonb, seq = seq + $5,
                      search_text = search_text || E'\\n' || $4
                WHERE workspace_id = $1 AND page_id = $2
             ), noted AS (
               UPDATE page_doc_unseen SET text = convert_to(rpad($4, octet_length(text)), 'UTF8')
                WHERE workspace_id = $1 AND page_id = $2
             ) UPDATE page_revision SET blocks = blocks || $3::jsonb
                WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(serde_json::to_string(&[block])?)
        .bind(line)
        .bind(i64::from(is_edited))
        .execute(self.pool)
        .await?;
        Ok(())
    }

    async fn type_at_the_end(
        &self,
        page: PageId,
        (generation, snapshot, seq): (i32, &[u8], i64),
        block: &Block,
    ) -> anyhow::Result<()> {
        let log: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT data FROM page_doc_update
              WHERE workspace_id = $1 AND page_id = $2 AND generation = $3 AND seq > $4 ORDER BY seq",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(generation)
        .bind(seq)
        .fetch_all(self.pool)
        .await?;
        let stored = Stored {
            snapshot: Some(snapshot),
            log: log.iter().map(Vec::as_slice).collect(),
        };
        let mut document = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
        let edit = Edit::Insert {
            parent: NodePath::ROOT,
            index: document.tree()?.children.len(),
            nodes: write(std::slice::from_ref(block))?,
        };
        let update = document.edit(document.revision(), &edit)?;
        sqlx::query(
            "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, writer)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(generation)
        .bind(seq + i64::try_from(log.len())? + 1)
        .bind(update.context("it changes nothing")?)
        .bind(self.epoch)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// Notes on a page from [`Bodies::log`] that `text` was deleted there unseen, and has to go back.
    ///
    /// # Errors
    ///
    /// Fails if the page has no content, or a note already.
    pub async fn note(&self, page: PageId, text: &str) -> anyhow::Result<()> {
        // Far behind what the page has of that client. No test can mean these characters by chance.
        let first: i64 = 1_000;
        let noted = sqlx::query(
            "INSERT INTO page_doc_unseen (workspace_id, page_id, generation, client_id, clock, starts, ends,
                                          text, element)
             SELECT workspace_id, page_id, generation, $3, $4, ARRAY[$4], ARRAY[$4 + $5], $6, 'textBlock'
               FROM page_doc WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(i64::try_from(CLIENT)?)
        .bind(first)
        .bind(i64::try_from(text.encode_utf16().count())?)
        .bind(text.as_bytes())
        .execute(self.pool)
        .await?;
        ensure!(noted.rows_affected() == 1, "the page has no content");
        Ok(())
    }

    /// Puts a file on a page.
    ///
    /// # Errors
    ///
    /// Fails if the workspace has a file with the same content already.
    pub async fn file(
        &self,
        page: PageId,
        name: &str,
        (media_type, content): (&str, &[u8]),
    ) -> anyhow::Result<FileId> {
        let id = FileId::generate();
        sqlx::query(
            "WITH blob AS (
               INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes, sha256,
                                  media_type)
               VALUES ($1, uuidv7(), 1, 'ready', $2, storage_charge($2), $3, $4) RETURNING id
             ), chunk AS (
               INSERT INTO blob_chunks (workspace_id, blob_id, seq, data) SELECT $1, id, 0, $5 FROM blob
             ) INSERT INTO files (workspace_id, id, page_id, blob_id, name, created_by)
               SELECT $1, $6, $7, id, $8, $9 FROM blob",
        )
        .bind(self.workspace.0)
        .bind(i64::try_from(content.len())?)
        .bind(Sha256::digest(content).to_vec())
        .bind(media_type)
        .bind(content)
        .bind(id.0)
        .bind(page.0)
        .bind(name)
        .bind(self.author.0)
        .execute(self.pool)
        .await?;
        Ok(id)
    }

    /// Stores that a page has links to others, as the projection of its content does.
    ///
    /// # Errors
    ///
    /// Fails if one is stored already.
    pub async fn link(&self, from: PageId, to: &[PageId]) -> anyhow::Result<()> {
        let targets: Vec<Uuid> = to.iter().map(|page| page.0).collect();
        sqlx::query(
            "INSERT INTO page_link (workspace_id, source_page_id, target_page_id)
             SELECT $1, $2, target FROM unnest($3::uuid[]) AS target",
        )
        .bind(self.workspace.0)
        .bind(from.0)
        .bind(targets)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

/// A paragraph with nothing but this text.
#[must_use]
pub fn paragraph(text: &str) -> Block {
    let text = Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    };
    Block::new(BlockContent::Paragraph { text: vec![text] })
}

/// Content for the pages of a [`PageWorld`].
///
/// ```text
/// extended         every kind of block, and the file `report.pdf`
///   damaged        cannot be read. "What was here", from before that
/// child            two lines in the log, and nothing made from them. It links to `extended`
/// restricted       empty, and links to `extended`
/// root             a paragraph, in its second document. The first is kept, because it was damaged
/// shared           a line in the log, and a note of text that has to go back
/// ```
///
/// All other pages were never edited. No table of bodies and files is empty.
#[derive(Debug, Clone)]
pub struct BodyWorld {
    /// What is on `extended`.
    pub written: Vec<Block>,
    pub written_at: BodyPoint,
    /// The last line on `child`.
    pub logged_at: BodyPoint,
    /// Below `extended`, whose readers can see it.
    pub damaged: PageId,
    /// The last version of `damaged` that can be read.
    pub last_good: BodyPoint,
    /// On `extended`.
    pub file: FileId,
    /// What is in `file`.
    pub file_content: &'static [u8],
}

impl Bodies<'_> {
    /// Puts the preview of a link on a page, without a picture, and counts it for whoever made it.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn preview(&self, page: PageId, href: &str) -> anyhow::Result<()> {
        sqlx::query(
            "WITH used AS (
               INSERT INTO link_preview_use (workspace_id, user_id, day, made)
               VALUES ($1, $5, (now() AT TIME ZONE 'UTC')::date, 1)
             ) INSERT INTO link_previews (workspace_id, id, page_id, href, href_sha256, state, asked_by, fetched_at,
                                        site, title)
             VALUES ($1, uuidv7(), $2, $3, $4, 'ready', $5, now(), 'example.org', 'An example')",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(href)
        .bind(Sha256::digest(href).to_vec())
        .bind(self.author.0)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

impl BodyWorld {
    pub const LINES: [&'static str; 2] = ["The first line", "The second line"];

    /// Fills the pages of a workspace.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
    ) -> anyhow::Result<Self> {
        let bodies = Bodies::new(db, workspace).await?;
        let written = every_block()?;
        let (page_id, file_content) = (pages.extended, b"%PDF-1.7\nThe report".as_slice());
        let damaged = Tree::new(db, workspace)
            .page(ParentRef::Page { page_id }, "Broken")
            .await?;
        bodies.link(pages.child, &[pages.extended]).await?;
        bodies.link(pages.restricted, &[pages.extended]).await?;
        bodies.recover(pages.root, &[paragraph("The plan")]).await?;
        bodies.log(pages.shared, &["Present: all"]).await?;
        bodies.note(pages.shared, "Absent: nobody").await?;
        bodies
            .preview(pages.extended, "https://example.org/")
            .await?;
        let pdf = ("application/pdf", file_content);
        Ok(Self {
            written_at: bodies.write(pages.extended, &written).await?,
            written,
            logged_at: bodies.log(pages.child, &Self::LINES).await?,
            damaged,
            last_good: bodies
                .damage(damaged, &[paragraph("What was here")])
                .await?,
            file: bodies.file(pages.extended, "report.pdf", pdf).await?,
            file_content,
        })
    }
}

/// A page with every kind of block.
///
/// # Errors
///
/// Fails if the generated file has another shape.
pub fn every_block() -> anyhow::Result<Vec<Block>> {
    let mut page: serde_json::Value = serde_json::from_str(EVERY_BLOCK)?;
    Ok(serde_json::from_value(page["blocks"].take())?)
}
