//! What an index is filled with. This is for the server itself and says nothing about who may read a page.

use std::collections::HashSet;

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SpaceId, TagId, UserId, WorkspaceId};
use zettel_doc::blocks::SearchText;

use super::uuids;
use crate::comments::{plain_text, said_in, there};
use crate::tree::part;
use crate::{Db, DbError};

/// How many versions one question gets.
const VERSIONS: i64 = if cfg!(test) { 3 } else { 20_000 };

/// `pages.search_version`: which state of a page something was made from. It has no order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SearchVersion(pub Uuid);

/// All that an index has to know about a live page, at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageToIndex {
    pub id: PageId,
    pub version: SearchVersion,
    pub list: AccessListId,
    pub space: SpaceId,
    /// The page that it is in.
    pub parent: Option<PageId>,
    pub author: Option<UserId>,
    pub tags: Vec<(TagId, String)>,
    pub edited: OffsetDateTime,
    pub created: OffsetDateTime,
    pub title: String,
    pub names: Vec<String>,
    pub text: SearchText,
    /// What people say about it, as plain text, in the order of the threads. Whoever can read the page reads them.
    pub comments: Vec<String>,
}

/// What came of asking for some pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PagesToIndex {
    pub pages: Vec<PageToIndex>,
    /// They are in the trash, or gone.
    pub gone: Vec<PageId>,
    /// There was too much text to read these as well. Ask for them again. Each with its list.
    pub left: Vec<(PageId, AccessListId)>,
}

#[derive(FromRow)]
struct Row {
    id: Uuid,
    search_version: Uuid,
    access_list_id: Uuid,
    space_id: Uuid,
    parent_id: Option<Uuid>,
    created_by: Option<Uuid>,
    tags: Vec<Uuid>,
    tag_names: Vec<String>,
    updated_at: OffsetDateTime,
    created_at: OffsetDateTime,
    title: String,
    other_names: Vec<String>,
    /// `None` if there was too much.
    search_text: Option<String>,
    said: Vec<String>,
}

impl Row {
    fn into_page(self, text: String) -> PageToIndex {
        PageToIndex {
            id: PageId(self.id),
            version: SearchVersion(self.search_version),
            list: AccessListId(self.access_list_id),
            space: SpaceId(self.space_id),
            parent: self.parent_id.map(PageId),
            author: self.created_by.map(UserId),
            tags: self
                .tags
                .into_iter()
                .map(TagId)
                .zip(self.tag_names)
                .collect(),
            edited: self.updated_at,
            created: self.created_at,
            title: self.title,
            names: self.other_names,
            text: SearchText::from_stored(text),
            comments: self
                .said
                .iter()
                .filter_map(|said| plain_text(said))
                .collect(),
        }
    }
}

impl Db {
    /// Every workspace that there is. One that was deleted is not, also while its rows are being removed.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn all_workspaces(&self) -> Result<Vec<WorkspaceId>, DbError> {
        let ids =
            sqlx::query_scalar("SELECT id FROM workspaces WHERE deleted_at IS NULL ORDER BY id");
        let ids: Vec<Uuid> = ids.fetch_all(&self.pool).await?;
        Ok(ids.into_iter().map(WorkspaceId).collect())
    }

    /// The version of every live page of a workspace and the list it is on, by id: a part of them, after `after`.
    /// Empty after the last one, and for a workspace that was deleted.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn search_versions(
        &self,
        workspace: WorkspaceId,
        after: Option<PageId>,
    ) -> Result<Vec<(PageId, SearchVersion, AccessListId)>, DbError> {
        let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
            "SELECT id, search_version, access_list_id FROM pages
              WHERE workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND id > $2 AND trashed_at IS NULL ORDER BY id LIMIT $3",
        )
        .bind(workspace.0)
        .bind(part::after(after.map(|page| page.0)))
        .bind(VERSIONS)
        .fetch_all(&self.pool)
        .await?;
        let rows = rows.into_iter();
        Ok(rows
            .map(|(id, version, list)| (PageId(id), SearchVersion(version), AccessListId(list)))
            .collect())
    }

    /// The list that each of these pages is on now. `None`: it is in the trash, or gone.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn lists_of(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
    ) -> Result<Vec<(PageId, Option<AccessListId>)>, DbError> {
        let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT asked.id, p.access_list_id FROM unnest($2::uuid[]) AS asked (id)
               LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = asked.id AND p.trashed_at IS NULL",
        )
        .bind(workspace.0)
        .bind(uuids(pages))
        .fetch_all(&self.pool)
        .await?;
        let rows = rows.into_iter();
        Ok(rows
            .map(|(page, list)| (PageId(page), list.map(AccessListId)))
            .collect())
    }

    /// Reads pages for an index, each as it is now. About `text` bytes of text at once, and one page at least. Those of a workspace that was deleted are gone.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_to_index(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
        text: usize,
    ) -> Result<PagesToIndex, DbError> {
        // The length of a text is known without reading it.
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "WITH sized AS (
               SELECT p.id, coalesce(octet_length(t.search_text), 0)::bigint AS bytes
                 FROM pages p
                 LEFT JOIN page_projection t ON t.workspace_id = $1 AND t.page_id = p.id
                WHERE p.workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                  AND p.id = ANY($2) AND p.trashed_at IS NULL
             ), chosen AS MATERIALIZED (
               SELECT id, sum(bytes) OVER (ORDER BY id) - bytes < $3 AS has_room FROM sized
             )
             SELECT p.id, p.search_version, p.access_list_id, p.space_id, p.parent_id, p.created_by, p.updated_at,
                    p.created_at, p.title, p.other_names, tagged.tags, tagged.tag_names, about.said,
                    CASE WHEN chosen.has_room THEN coalesce(t.search_text, '') END AS search_text
               FROM chosen
               JOIN pages p ON p.workspace_id = $1 AND p.id = chosen.id
               LEFT JOIN page_projection t ON t.workspace_id = $1 AND t.page_id = p.id
              CROSS JOIN LATERAL (
                SELECT coalesce(array_agg(o.id ORDER BY o.id), '{}') AS tags,
                       coalesce(array_agg(o.name ORDER BY o.id), '{}') AS tag_names
                  FROM property_values v
                  JOIN properties r ON r.workspace_id = $1 AND r.id = v.property_id AND r.role = 'tags'
                  JOIN property_options o
                    ON o.workspace_id = $1 AND o.property_id = v.property_id AND o.id = v.option_id
                 WHERE v.workspace_id = $1 AND v.page_id = p.id) tagged
              CROSS JOIN LATERAL (
                SELECT coalesce(array_agg(c.body::text ORDER BY c.thread_id, c.id), '{}') AS said
                  FROM comment_threads t
                  JOIN comments c ON ",
            said_in!("c", "t.page_id", "t.id"),
            "
                 WHERE t.workspace_id = $1 AND t.page_id = p.id AND ",
            there!("t"),
            ") about",
        ))
        .bind(workspace.0)
        .bind(uuids(pages))
        .bind(i64::try_from(text).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await?;
        let mut found = PagesToIndex::default();
        let mut gone: HashSet<PageId> = pages.iter().copied().collect();
        for mut row in rows {
            gone.remove(&PageId(row.id));
            match row.search_text.take() {
                Some(text) => found.pages.push(row.into_page(text)),
                None => found
                    .left
                    .push((PageId(row.id), AccessListId(row.access_list_id))),
            }
        }
        found.gone = gone.into_iter().collect();
        Ok(found)
    }
}
