//! Tags on pages, written with SQL alone.

use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{BlockColor, PageId, TagId, WorkspaceId};

use super::pages::{PageWorld, position};
use super::world::Fixture;
use crate::TestDb;

/// Makes the tags of one workspace. They are the options of its property with the role `tags`.
#[derive(Debug, Clone, Copy)]
pub struct Tags<'a> {
    pool: &'a PgPool,
    workspace: WorkspaceId,
    property: Uuid,
}

impl<'a> Tags<'a> {
    /// Gives the workspace the property, unless it has it.
    ///
    /// # Errors
    ///
    /// Fails if a statement does, like everything here.
    pub async fn new(db: &'a TestDb, workspace: &Fixture) -> anyhow::Result<Self> {
        let property = sqlx::query_scalar(
            "INSERT INTO properties (workspace_id, id, name, type, role)
             VALUES ($1, uuidv7(), 'Tags', 'multi_select', 'tags')
             ON CONFLICT (role, workspace_id) WHERE role IS NOT NULL
             DO UPDATE SET role = excluded.role RETURNING id",
        )
        .bind(workspace.id.0)
        .fetch_one(db.pool())
        .await?;
        Ok(Self {
            pool: db.pool(),
            workspace: workspace.id,
            property,
        })
    }

    /// The property that holds the tags.
    #[must_use]
    pub fn property(&self) -> Uuid {
        self.property
    }

    /// A tag that is on `pages`.
    ///
    /// # Errors
    ///
    /// Fails if there is one with this name already.
    pub async fn tag(
        &self,
        name: &str,
        color: BlockColor,
        pages: &[PageId],
    ) -> anyhow::Result<TagId> {
        let others: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM property_options WHERE workspace_id = $1 AND property_id = $2",
        )
        .bind(self.workspace.0)
        .bind(self.property)
        .fetch_one(self.pool)
        .await?;
        let id = TagId::generate();
        let pages: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
        sqlx::query(
            "WITH tag AS (
               INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
               VALUES ($1, $2, $3, $4, $5, $7)
             ) INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
               SELECT $1, page, $2, $3, $3 FROM unnest($6::uuid[]) AS page",
        )
        .bind(self.workspace.0)
        .bind(self.property)
        .bind(id.0)
        .bind(name)
        .bind(color.as_str())
        .bind(pages)
        .bind(position(others.try_into()?))
        .execute(self.pool)
        .await?;
        Ok(id)
    }
}

/// Tags on the pages of a [`PageWorld`].
///
/// ```text
/// Read me      `extended`, which the guest reads as well, and `child`
/// internal     `child` and `trashed`
/// Personnel    `restricted`, which the member alone reads
/// Someday      no page
/// ```
#[derive(Debug, Clone, Copy)]
pub struct TagWorld {
    pub read_me: TagId,
    pub internal: TagId,
    pub personnel: TagId,
    /// On no page.
    pub unused: TagId,
}

impl TagWorld {
    /// Tags the pages of a workspace.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
    ) -> anyhow::Result<Self> {
        let tags = Tags::new(db, workspace).await?;
        let (blue, rose) = (BlockColor::Blue, BlockColor::Rose);
        let (child, extended) = (pages.child, pages.extended);
        Ok(Self {
            read_me: tags.tag("Read me", blue, &[extended, child]).await?,
            internal: tags.tag("internal", blue, &[child, pages.trashed]).await?,
            personnel: tags.tag("Personnel", rose, &[pages.restricted]).await?,
            unused: tags.tag("Someday", BlockColor::Grey, &[]).await?,
        })
    }
}
