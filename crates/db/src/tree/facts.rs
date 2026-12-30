//! What there is to say about a page beside its text, for whoever reads that.

use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgExecutor};
use zettel_api::{Icon, PageId, PageTitle, Subpages, TagName, Timestamp};

use super::page_tree::subpages;
use super::way::{Way, WayRow, way};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

/// What its reader may know about a page. Nobody else is named in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFacts {
    pub about: PageAbout,
    /// By name.
    pub tags: Vec<TagName>,
    pub subpages: Subpages,
}

/// What the page is, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageAbout {
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub edited_at: Timestamp,
    pub way: Way,
}

#[derive(FromRow)]
struct AboutRow {
    title: String,
    icon: Option<String>,
    updated_at: OffsetDateTime,
    #[sqlx(flatten)]
    way: WayRow,
}

const ABOUT: &str = concat!(
    readable_cte!(),
    "SELECT p.title, p.icon, p.updated_at, ",
    way!(columns),
    " FROM pages p
      LEFT JOIN access_lists top
        ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL",
    way!(joins),
    " WHERE p.workspace_id = $1 AND p.id = $5 AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
);

/// What a page is, and where, whether it is in the trash or not.
pub(super) async fn about(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
) -> Result<PageAbout, DbError> {
    let found = as_reader::<AboutRow>(ABOUT, scope).bind(page.0);
    let row = found.fetch_optional(conn).await?.ok_or(Refusal::NO_PAGE)?;
    Ok(PageAbout {
        title: decode(row.title)?,
        icon: row.icon.map(decode).transpose()?,
        edited_at: row.updated_at.into(),
        way: row.way.try_into()?,
    })
}

impl Db {
    /// What there is to say about a page beside its text, as its reader sees it now, also when it is in the trash. The pages
    /// below it that are in the trash are not counted.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if they lost their access since. Otherwise fails if a query fails.
    pub async fn page_facts(&self, page: &PageAccess) -> Result<PageFacts, DbError> {
        let (scope, id) = (page.scope(), page.page_id());
        let (about, tags, subpages) = tokio::try_join!(
            about(&self.pool, scope, id),
            self.tags_on_page(page),
            subpages(&self.pool, scope, id),
        )?;
        Ok(PageFacts {
            about,
            tags: tags.into_iter().map(|tag| tag.name).collect(),
            subpages,
        })
    }
}
