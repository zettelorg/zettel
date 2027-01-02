//! Which pages have to be read by a model, and what it reads.

use futures_util::{FutureExt as _, TryFutureExt as _};
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_doc::blocks::SearchText;
use zettel_meaning::{MOST_CHARACTERS, MOST_PIECES, MadeBy, PagePassages};

use super::models::ReadSpaces;
use super::stored::StoredRow;
use crate::assistant::is_open;
use crate::codec::decode;
use crate::comments::{plain_text, said_in, there};
use crate::inspect::is_unreadable;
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
    /// A page for this model to read. `None` if it is in the trash, or gone, or its workspace is, or in a space that is closed to
    /// this model.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_to_read(
        &self,
        workspace: WorkspaceId,
        page: PageId,
        (made_by, spaces): (MadeBy, ReadSpaces),
    ) -> Result<Option<PageToRead>, DbError> {
        let before = sqlx::query_as::<_, Before>(
            "SELECT search_version, made_by, of_text, of_comments FROM page_meaning
              WHERE workspace_id = $1 AND page_id = $2 AND made_by = $3",
        )
        .bind(workspace.0)
        .bind(page.0)
        .bind(made_by.to_stored().to_vec())
        .fetch_optional(&self.pool);
        // Every comment is a piece at least, so there are never more of them than pieces.
        let row = sqlx::query_as(concat!(
            "SELECT p.search_version, p.title, coalesce(left(t.search_text, $3), '') AS text, about.said
               FROM pages p
               JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
               JOIN spaces s ON s.workspace_id = p.workspace_id AND s.id = p.space_id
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
              WHERE p.workspace_id = $1 AND p.id = $2 AND p.trashed_at IS NULL AND ($5 OR ",
            is_open!("s"),
            ")"
        ))
        .bind(workspace.0)
        .bind(page.0)
        .bind(decode::<_, i32>(MOST_CHARACTERS)?)
        .bind(decode::<_, i64>(MOST_PIECES)?)
        .bind(spaces.are_all())
        .fetch_optional(&self.pool);
        // What the disk has lost is as good as nothing: it is made anew.
        let before = before.map(|before| match before.map_err(DbError::from) {
            Err(error) if is_unreadable(&error) => Ok(None),
            before => before,
        });
        let row = row.map_err(DbError::from);
        let (row, before): (Option<Row>, _) = tokio::try_join!(row, before)?;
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
