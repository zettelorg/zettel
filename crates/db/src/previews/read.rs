//! What a page shows of its links.

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    FileId, LinkPreview, LinkPreviewContent, LinkPreviewId, LinkPreviewList, PreviewDescription,
    PreviewHost, PreviewTitle,
};

use super::life::shown_preview;
use crate::codec::decode;
use crate::tree::part;
use crate::{Db, DbError, PageAccess};

/// How many one part of the list has. The API says so too, at [`LinkPreviewList`].
const PART: u16 = 100;

/// The columns `id, href, state, fetched_at, host, title, description, picture_id` of `link_previews`.
#[derive(FromRow)]
pub(crate) struct PreviewRow {
    id: Uuid,
    href: String,
    state: String,
    fetched_at: Option<OffsetDateTime>,
    host: Option<String>,
    title: Option<String>,
    description: Option<String>,
    picture_id: Option<Uuid>,
}

impl PreviewRow {
    /// The texts of a stranger are cleaned again as they are read, by the rule of today. What was stored under an
    /// older rule and has a character in it that the rule no longer takes is so shown without it, and cannot keep
    /// anybody from the previews of its page. A host that is none by the rule of today shows nothing, until the link
    /// is fetched again.
    pub(crate) fn read(self) -> Result<LinkPreview, DbError> {
        let found = self
            .fetched_at
            .zip(self.host.as_deref().and_then(PreviewHost::of));
        let shown = found.map(|(fetched_at, host)| LinkPreviewContent {
            title: self.title.as_deref().and_then(PreviewTitle::of),
            description: self.description.as_deref().and_then(PreviewDescription::of),
            host,
            picture: self.picture_id.map(FileId),
            fetched_at: fetched_at.into(),
        });
        Ok(LinkPreview {
            id: LinkPreviewId(self.id),
            href: decode(self.href)?,
            state: decode(self.state.as_str())?,
            shown,
        })
    }
}

impl Db {
    /// A part of the previews of a page, oldest first, from the one after `after` on. One whose link the text of
    /// the page has no more is not among them. None on a server that shows no stored preview.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_previews(
        &self,
        page: &PageAccess,
        after: Option<LinkPreviewId>,
    ) -> Result<LinkPreviewList, DbError> {
        if !self.stored_previews.are_given() {
            let (previews, next) = (Vec::new(), None);
            return Ok(LinkPreviewList { previews, next });
        }
        let rows: Vec<PreviewRow> = sqlx::query_as(concat!(
            "SELECT v.id, v.href, v.state, v.fetched_at, v.host, v.title, v.description, v.picture_id
               FROM link_previews v
              WHERE v.workspace_id = $1 AND v.page_id = $2 AND ($3::uuid IS NULL OR v.id > $3) AND ",
            shown_preview!("v"),
            " ORDER BY v.id LIMIT $4"
        ))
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
