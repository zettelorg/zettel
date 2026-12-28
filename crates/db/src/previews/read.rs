//! What a page shows of its links.

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{FileId, LinkPreview, LinkPreviewContent, LinkPreviewId, LinkPreviewList};

use crate::codec::decode;
use crate::tree::part;
use crate::{Db, DbError, PageAccess};

/// How many one part of the list has. The API says so too, at [`LinkPreviewList`].
const PART: u16 = 100;

#[derive(FromRow)]
pub(super) struct PreviewRow {
    id: Uuid,
    href: String,
    state: String,
    fetched_at: Option<OffsetDateTime>,
    site: Option<String>,
    title: Option<String>,
    description: Option<String>,
    picture_id: Option<Uuid>,
}

impl PreviewRow {
    pub(super) fn read(self) -> Result<LinkPreview, DbError> {
        let found = self.fetched_at.zip(self.site);
        Ok(LinkPreview {
            id: LinkPreviewId(self.id),
            href: decode(self.href)?,
            state: decode(self.state.as_str())?,
            shown: found.map(|(fetched_at, site)| LinkPreviewContent {
                title: self.title,
                description: self.description,
                site,
                picture: self.picture_id.map(FileId),
                fetched_at: fetched_at.into(),
            }),
        })
    }
}

impl Db {
    /// A part of the previews of a page, oldest first, from the one after `after` on.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_previews(
        &self,
        page: &PageAccess,
        after: Option<LinkPreviewId>,
    ) -> Result<LinkPreviewList, DbError> {
        let rows: Vec<PreviewRow> = sqlx::query_as(
            "SELECT id, href, state, fetched_at, site, title, description, picture_id
               FROM link_previews
              WHERE workspace_id = $1 AND page_id = $2 AND ($3::uuid IS NULL OR id > $3)
              ORDER BY id LIMIT $4",
        )
        .bind(page.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(after.map(|preview| preview.0))
        .bind(part::limit(PART))
        .fetch_all(&self.pool)
        .await?;
        let (rows, next) = part::cut(rows, PART, |row| LinkPreviewId(row.id));
        let previews = rows.into_iter().map(PreviewRow::read);
        Ok(LinkPreviewList {
            previews: previews.collect::<Result<_, _>>()?,
            next,
        })
    }
}
