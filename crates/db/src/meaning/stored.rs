//! Storing the numbers of a page, and getting them again.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_meaning::{Damaged, MadeBy, OfComments, OfText, PagePassages, Stored};

use crate::codec::uuids;
use crate::search::SearchVersion;
use crate::{Db, DbError};

/// What a model has made of a page.
#[derive(Debug, Clone, Copy)]
pub struct NewMeaning<'a> {
    /// The page as it was read. If it is another one by now, it is read once more.
    pub version: SearchVersion,
    pub made_by: MadeBy,
    pub passages: &'a PagePassages,
}

/// The numbers of some pages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meanings {
    /// In no order.
    pub pages: Vec<(PageId, PagePassages)>,
    /// What is stored of these is not what was written.
    pub damaged: Vec<PageId>,
}

/// The columns of a row, as they are in every statement that reads them.
#[derive(Debug, FromRow)]
pub(super) struct StoredRow {
    made_by: Vec<u8>,
    of_text: Vec<u8>,
    of_comments: Vec<u8>,
}

impl StoredRow {
    fn made_by(&self) -> Result<MadeBy, Damaged> {
        // The table has no other length.
        let made_by = self.made_by.as_slice().try_into();
        made_by
            .map(MadeBy::from_stored)
            .map_err(|_error| Damaged::Length)
    }

    /// Nothing if another model than `now` has made it.
    pub(super) fn read(&self, now: MadeBy) -> Result<Option<PagePassages>, Damaged> {
        let made_by = self.made_by()?;
        let text = Stored {
            made_by,
            passages: &self.of_text,
        };
        let comments = Stored {
            made_by,
            passages: &self.of_comments,
        };
        let read = text.read(now)?.zip(comments.read(now)?);
        Ok(read.map(|(text, comments)| PagePassages { text, comments }))
    }

    /// Whether it can be read, whoever has made it.
    pub(super) fn inspect(&self) -> Result<(), Damaged> {
        let made_by = self.made_by()?;
        let stored = |passages| Stored { made_by, passages };
        stored(&self.of_text).inspect::<OfText>()?;
        stored(&self.of_comments).inspect::<OfComments>()
    }
}

/// A row beside the page that it is of.
#[derive(FromRow)]
struct Row {
    page_id: Uuid,
    #[sqlx(flatten)]
    stored: StoredRow,
}

impl Db {
    /// Stores what a model has made of a page, in place of what there was. Says whether there is such a page: nothing is
    /// stored for one that is in the trash or gone.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn store_meaning(
        &self,
        workspace: WorkspaceId,
        page: PageId,
        new: NewMeaning<'_>,
    ) -> Result<bool, DbError> {
        let stored = sqlx::query(
            "INSERT INTO page_meaning (workspace_id, page_id, search_version, made_by, of_text, of_comments)
             SELECT p.workspace_id, p.id, $3, $4, $5, $6 FROM pages p
               JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
              WHERE p.workspace_id = $1 AND p.id = $2 AND p.trashed_at IS NULL
             ON CONFLICT (workspace_id, page_id) DO UPDATE SET
                    search_version = excluded.search_version, made_by = excluded.made_by,
                    of_text = excluded.of_text, of_comments = excluded.of_comments",
        )
        .bind(workspace.0)
        .bind(page.0)
        .bind(new.version.0)
        .bind(&new.made_by.to_stored()[..])
        .bind(new.passages.text.to_stored())
        .bind(new.passages.comments.to_stored())
        .execute(&self.pool)
        .await?;
        Ok(stored.rows_affected() > 0)
    }

    /// Notes that a page was read as it is now, and has the same pieces as before: it was moved, or got a tag.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn keep_meaning(
        &self,
        workspace: WorkspaceId,
        page: PageId,
        version: SearchVersion,
        made_by: MadeBy,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE page_meaning SET search_version = $3
              WHERE workspace_id = $1 AND page_id = $2 AND made_by = $4",
        )
        .bind(workspace.0)
        .bind(page.0)
        .bind(version.0)
        .bind(&made_by.to_stored()[..])
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Takes away what cannot be read, so that these pages count as never read.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn forget_meanings(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
    ) -> Result<(), DbError> {
        sqlx::query("DELETE FROM page_meaning WHERE workspace_id = $1 AND page_id = ANY($2)")
            .bind(workspace.0)
            .bind(uuids(pages))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The numbers of those of these pages that this model has read. Nothing of a page in the trash.
    ///
    /// **Ask for pages that somebody can read, and for no others**: see [`crate::meaning`].
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn meanings(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
        made_by: MadeBy,
    ) -> Result<Meanings, DbError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT m.page_id, m.made_by, m.of_text, m.of_comments
               FROM unnest($2::uuid[]) AS asked (id)
               JOIN page_meaning m ON m.workspace_id = $1 AND m.page_id = asked.id AND m.made_by = $3
               JOIN pages p ON p.workspace_id = $1 AND p.id = asked.id AND p.trashed_at IS NULL
               JOIN workspaces w ON w.id = $1 AND w.deleted_at IS NULL",
        )
        .bind(workspace.0)
        .bind(uuids(pages))
        .bind(&made_by.to_stored()[..])
        .fetch_all(&self.pool)
        .await?;
        let mut found = Meanings::default();
        for Row { page_id, stored } in rows {
            let page = PageId(page_id);
            match stored.read(made_by) {
                Ok(passages) => found
                    .pages
                    .extend(passages.map(|passages| (page, passages))),
                Err(damage) => {
                    tracing::warn!(page = %page_id, %damage, "what search knows of the meaning of a page is damaged");
                    found.damaged.push(page);
                }
            }
        }
        Ok(found)
    }
}
