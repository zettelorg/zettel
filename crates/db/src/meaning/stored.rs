//! Storing the numbers of a page, and getting them again.

use std::marker::PhantomData;

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_meaning::{Damaged, Kind, MadeBy, OfComments, OfText, PagePassages, Passages, Stored};

use crate::codec::{decode, uuids};
use crate::inspect::is_unreadable;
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

/// What a model has made of the texts of some pages, or of what people say about them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meanings<K> {
    /// Of how many of the pages this says something: of the first ones, at least one. There was no room for the rest.
    pub asked: usize,
    /// In no order. A page that this model has not read is not among them, nor one in the trash.
    pub pages: Vec<(PageId, StoredMeaning<K>)>,
}

/// As it is stored. To read it takes the processor a moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMeaning<K> {
    made_by: MadeBy,
    passages: Vec<u8>,
    kind: PhantomData<K>,
}

impl<K: Kind> StoredMeaning<K> {
    /// Nothing if another model than `now` has made it.
    ///
    /// # Errors
    ///
    /// Fails if it is not what was written.
    pub fn read(&self, now: MadeBy) -> Result<Option<Passages<K>>, Damaged> {
        let (made_by, passages) = (self.made_by, self.passages.as_slice());
        Stored { made_by, passages }.read(now)
    }
}

fn made_by(stored: &[u8]) -> Result<MadeBy, Damaged> {
    // The table has no other length.
    let stored = stored.try_into().map_err(|_error| Damaged::Length)?;
    Ok(MadeBy::from_stored(stored))
}

/// The columns of a row, as they are in every statement that reads them.
#[derive(Debug, FromRow)]
pub(super) struct StoredRow {
    made_by: Vec<u8>,
    of_text: Vec<u8>,
    of_comments: Vec<u8>,
}

impl StoredRow {
    /// Nothing if another model than `now` has made it.
    pub(super) fn read(&self, now: MadeBy) -> Result<Option<PagePassages>, Damaged> {
        let made_by = made_by(&self.made_by)?;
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
        let made_by = made_by(&self.made_by)?;
        let stored = |passages| Stored { made_by, passages };
        stored(&self.of_text).inspect::<OfText>()?;
        stored(&self.of_comments).inspect::<OfComments>()
    }
}

/// One column of the first pages, as many as there is room for, and nothing in it for the others. How long a value is
/// Postgres knows without reading it. Each page is looked up by its key: a join would read all of a small table, and with it
/// what the disk has lost of other pages.
macro_rules! meanings_of {
    ($column:literal) => {
        concat!(
            "WITH sized AS (
               SELECT asked.place, asked.id AS page_id, m.bytes
                 FROM unnest($2::uuid[]) WITH ORDINALITY AS asked (id, place)
                CROSS JOIN LATERAL (
                  SELECT made_by, octet_length(",
            $column,
            ")::bigint AS bytes FROM page_meaning WHERE workspace_id = $1 AND page_id = asked.id OFFSET 0) m
                 JOIN pages p ON p.workspace_id = $1 AND p.id = asked.id AND p.trashed_at IS NULL
                 JOIN workspaces w ON w.id = $1 AND w.deleted_at IS NULL
                WHERE m.made_by = $3
             ), chosen AS MATERIALIZED (
               SELECT place, page_id, sum(bytes) OVER (ORDER BY place) - bytes < $4 AS has_room FROM sized
             )
             SELECT place, page_id, CASE WHEN has_room THEN
                      (SELECT ",
            $column,
            " FROM page_meaning WHERE workspace_id = $1 AND page_id = chosen.page_id) END
               FROM chosen"
        )
    };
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

    /// What this model has made of the texts of the first of these pages: of so many that it is about `bytes`.
    ///
    /// **Ask for pages that somebody can read, and for no others**: see [`crate::meaning`].
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn text_meanings(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
        made_by: MadeBy,
        bytes: usize,
    ) -> Result<Meanings<OfText>, DbError> {
        self.meanings(meanings_of!("of_text"), (workspace, pages), made_by, bytes)
            .await
    }

    /// The same of what people say about them. **Only for somebody who is told that**: nothing else asks for this column, so
    /// that not even the time tells of it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn comment_meanings(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
        made_by: MadeBy,
        bytes: usize,
    ) -> Result<Meanings<OfComments>, DbError> {
        self.meanings(
            meanings_of!("of_comments"),
            (workspace, pages),
            made_by,
            bytes,
        )
        .await
    }

    async fn meanings<K>(
        &self,
        sql: &'static str,
        (workspace, pages): (WorkspaceId, &[PageId]),
        made_by: MadeBy,
        bytes: usize,
    ) -> Result<Meanings<K>, DbError> {
        let mut pages = pages;
        let model = made_by.to_stored();
        let rows: Vec<(i64, Uuid, Option<Vec<u8>>)> = loop {
            let rows = sqlx::query_as(sql)
                .bind(workspace.0)
                .bind(uuids(pages))
                .bind(&model[..])
                .bind(i64::try_from(bytes).unwrap_or(i64::MAX));
            match rows.fetch_all(&self.pool).await.map_err(DbError::from) {
                // Postgres gives all of them up for one that the disk has lost. It is alone in the end, and as good as never
                // read.
                Err(error) if is_unreadable(&error) && pages.len() > 1 => {
                    pages = &pages[..pages.len() / 2];
                }
                Err(error) if is_unreadable(&error) => break Vec::new(),
                rows => break rows?,
            }
        };
        // The first one for which there was no room.
        let left = rows.iter().filter(|(_, _, passages)| passages.is_none());
        let left = left.map(|(place, ..)| *place).min();
        let asked = match left {
            Some(place) => decode::<_, usize>(place)? - 1,
            None => pages.len(),
        };
        let pages = rows.into_iter().filter_map(|(_, page, passages)| {
            let stored = StoredMeaning {
                made_by,
                passages: passages?,
                kind: PhantomData,
            };
            Some((PageId(page), stored))
        });
        Ok(Meanings {
            asked,
            pages: pages.collect(),
        })
    }
}
