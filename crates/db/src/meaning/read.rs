//! Which pages have to be read by a model, and what it reads.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_doc::blocks::SearchText;
use zettel_meaning::{MOST_CHARACTERS, MOST_PIECES, MadeBy, PagePassages};

use super::stored::StoredRow;
use crate::codec::decode;
use crate::comments::{plain_text, said_in, there};
use crate::search::SearchVersion;
use crate::{Db, DbError};

/// A page as a model reads it.
#[derive(Debug, Clone)]
pub struct PageToRead {
    pub version: SearchVersion,
    pub title: String,
    /// As far as anything of it counts.
    pub text: SearchText,
    /// What people say about it, the newest first.
    pub comments: Vec<String>,
    /// What the same model has made of it before. `None` if it has not, or if that is damaged.
    pub before: Option<PagePassages>,
    /// It was read as it is now.
    pub is_read: bool,
}

#[derive(FromRow)]
struct Row {
    search_version: Uuid,
    title: String,
    text: String,
    said: Vec<String>,
}

/// What there is of the page, with the version of it that was read.
#[derive(FromRow)]
struct Before {
    search_version: Uuid,
    #[sqlx(flatten)]
    stored: StoredRow,
}

impl Db {
    /// Pages that this model has not read as they are now, the last edited first, up to `limit` of them. None of a
    /// workspace that was deleted.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_without_meaning(
        &self,
        workspace: WorkspaceId,
        made_by: MadeBy,
        limit: u32,
    ) -> Result<Vec<PageId>, DbError> {
        let pages: Vec<Uuid> = sqlx::query_scalar(
            "SELECT p.id FROM pages p
               LEFT JOIN page_meaning m ON m.workspace_id = $1 AND m.page_id = p.id
              WHERE p.workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND p.trashed_at IS NULL
                AND (m.page_id IS NULL OR m.search_version <> p.search_version OR m.made_by <> $2)
              ORDER BY p.updated_at DESC, p.id DESC LIMIT $3",
        )
        .bind(workspace.0)
        .bind(&made_by.to_stored()[..])
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        Ok(pages.into_iter().map(PageId).collect())
    }

    /// A page for this model to read. `None` if it is in the trash, or gone, or its workspace is.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_to_read(
        &self,
        workspace: WorkspaceId,
        page: PageId,
        made_by: MadeBy,
    ) -> Result<Option<PageToRead>, DbError> {
        let before = sqlx::query_as(
            "SELECT search_version, made_by, of_text, of_comments FROM page_meaning
              WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(workspace.0)
        .bind(page.0)
        .fetch_optional(&self.pool);
        // Every comment is a piece at least, so there are never more of them than pieces.
        let row = sqlx::query_as(concat!(
            "SELECT p.search_version, p.title, coalesce(left(t.search_text, $3), '') AS text, about.said
               FROM pages p
               JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
               LEFT JOIN page_projection t ON t.workspace_id = $1 AND t.page_id = p.id
              CROSS JOIN LATERAL (
                SELECT coalesce(array_agg(last.body ORDER BY last.id DESC), '{}') AS said FROM (
                  SELECT c.id, c.body::text AS body
                    FROM comment_threads t
                    JOIN comments c ON ",
            said_in!("c", "t.page_id", "t.id"),
            "
                   WHERE t.workspace_id = $1 AND t.page_id = p.id AND ",
            there!("t"),
            " ORDER BY c.id DESC LIMIT $4) last) about
              WHERE p.workspace_id = $1 AND p.id = $2 AND p.trashed_at IS NULL",
        ))
        .bind(workspace.0)
        .bind(page.0)
        .bind(decode::<_, i32>(MOST_CHARACTERS)?)
        .bind(decode::<_, i64>(MOST_PIECES)?)
        .fetch_optional(&self.pool);
        let (row, before): (Option<Row>, Option<Before>) = tokio::try_join!(row, before)?;
        Ok(row.map(|row| row.read(before, made_by)))
    }
}

impl Row {
    fn read(self, before: Option<Before>, made_by: MadeBy) -> PageToRead {
        // What is damaged is made anew, also if it was made of the page as it is now.
        let known = before.and_then(|before| {
            let passages = before.stored.read(made_by).ok().flatten()?;
            Some((before.search_version, passages))
        });
        let (version, before) = known.unzip();
        PageToRead {
            is_read: version == Some(self.search_version),
            version: SearchVersion(self.search_version),
            title: self.title,
            text: SearchText::from_stored(self.text),
            comments: self.said.iter().filter_map(|it| plain_text(it)).collect(),
            before,
        }
    }
}
