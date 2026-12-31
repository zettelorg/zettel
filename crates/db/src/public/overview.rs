//! Public links as the people of a workspace see them.

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    NoNext, PageId, PagePublicLinks, PartOf, PublicAbove, PublicLink, PublicLinkAddress,
    PublicLinkEnding, PublicLinkId, PublicLinkPage, PublicLinkSettings, PublicLinkStanding,
    WorkspacePublicLink, WorkspacePublicLinks, WorkspaceRole,
};

use super::manage::manages;
use super::{not_over, shows_page_cte};
use crate::access::{as_reader, readable_cte, readable_level};
use crate::codec::decode;
use crate::tenancy::{person, read_all};
use crate::tree::part;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

/// What [`LinkRow`] reads from `public_links l`, with the two joins that it needs.
macro_rules! link_columns {
    () => {
        concat!(
            "l.id, l.name, l.shows, l.ends_at, l.made_at, l.opened, l.last_opened_at,
             l.made_by, maker.display_name AS maker_name, l.kept_by, keeper.display_name AS keeper_name,
             keeper.disabled_by_provider AS rests, ",
            $crate::public::address::is_kept!()
        )
    };
}
macro_rules! link_people {
    () => {
        " JOIN users keeper ON keeper.id = l.kept_by LEFT JOIN users maker ON maker.id = l.made_by "
    };
}
pub(super) use {link_columns, link_people};

#[derive(FromRow)]
pub(super) struct LinkRow {
    id: Uuid,
    name: Option<String>,
    shows: String,
    ends_at: Option<OffsetDateTime>,
    made_at: OffsetDateTime,
    opened: i32,
    last_opened_at: Option<OffsetDateTime>,
    made_by: Option<Uuid>,
    maker_name: Option<String>,
    kept_by: Uuid,
    keeper_name: String,
    rests: bool,
    is_kept: bool,
}

impl LinkRow {
    /// The link for somebody who may know everything about it.
    pub(super) fn read(self) -> Result<PublicLink, DbError> {
        let row = self;
        let kept_by = person(Some(row.kept_by), Some(row.keeper_name))?;
        Ok(PublicLink {
            standing: if row.rests {
                PublicLinkStanding::Rests
            } else {
                PublicLinkStanding::Open
            },
            id: PublicLinkId(row.id),
            settings: PublicLinkSettings {
                name: row.name.map(decode).transpose()?,
                shows: decode(row.shows.as_str())?,
                ends_at: row.ends_at.map(Into::into),
            },
            address: if row.is_kept {
                PublicLinkAddress::Kept
            } else {
                PublicLinkAddress::ShownOnce
            },
            made_by: person(row.made_by, row.maker_name)?,
            made_at: row.made_at.into(),
            kept_by: kept_by.ok_or_else(|| {
                DbError::Internal(anyhow::anyhow!("a public link that nobody keeps"))
            })?,
            opened: decode(row.opened)?,
            last_opened_at: row.last_opened_at.map(Into::into),
        })
    }
}

#[derive(FromRow)]
struct AboveRow {
    page_id: Uuid,
    /// `None` for a page that the reader may not open.
    title: Option<String>,
}

impl TryFrom<AboveRow> for PublicAbove {
    type Error = DbError;

    fn try_from(row: AboveRow) -> Result<Self, DbError> {
        Ok(match row.title {
            Some(title) => Self::Page {
                page_id: PageId(row.page_id),
                title: decode(title)?,
            },
            None => Self::HiddenPage,
        })
    }
}

#[derive(FromRow)]
struct ListedRow {
    #[sqlx(flatten)]
    link: LinkRow,
    page_id: Uuid,
    /// `None` for a page that the reader may not open, and so is `level`.
    title: Option<String>,
    icon: Option<String>,
    level: Option<i16>,
}

impl ListedRow {
    /// The link as an admin sees it. Of a page that they cannot open they learn neither what it is called nor
    /// what its link is called: somebody who can open it chose both.
    fn read(self) -> Result<WorkspacePublicLink, DbError> {
        let row = self;
        let mut link = row.link.read()?;
        let page = match (row.title, row.level) {
            (Some(title), Some(level)) => PublicLinkPage::Page {
                page_id: PageId(row.page_id),
                title: decode(title)?,
                icon: row.icon.map(decode).transpose()?,
                ending: if manages(decode(level)?) {
                    PublicLinkEnding::Allowed
                } else {
                    PublicLinkEnding::TakesFullAccess
                },
            },
            (None, _) | (_, None) => {
                link.settings.name = None;
                PublicLinkPage::HiddenPage
            }
        };
        Ok(WorkspacePublicLink { page, link })
    }
}

impl Db {
    /// How a page can be read without an account: by its own links, and by those of pages above it.
    ///
    /// # Errors
    ///
    /// [`Refusal::LEVEL_TOO_LOW`] below full access. Otherwise fails if a query fails.
    pub async fn page_public_links(&self, page: &PageAccess) -> Result<PagePublicLinks, DbError> {
        if !manages(page.level()) {
            return Err(Refusal::LEVEL_TOO_LOW.into());
        }
        let workspace = page.scope().workspace_id();
        // Nobody is asked for them to go: that is work for the background.
        let dead = self.dead_links_in(workspace).await?;
        let own = sqlx::query_as::<_, LinkRow>(concat!(
            "SELECT ",
            link_columns!(),
            " FROM public_links l ",
            link_people!(),
            "WHERE l.workspace_id = $1 AND l.page_id = $2 AND ",
            not_over!("l"),
            " AND l.id <> ALL($3) ORDER BY l.id DESC"
        ))
        .bind(workspace.0)
        .bind(page.page_id().0)
        .bind(dead);
        let sql = concat!(
            readable_cte!(),
            ", ",
            shows_page_cte!("$5"),
            " SELECT p.id AS page_id,
                     CASE WHEN p.access_list_id IN (SELECT id FROM readable) THEN p.title END AS title
                FROM public JOIN pages p ON p.workspace_id = $1 AND p.id = public.page_id
               WHERE public.distance > 0 ORDER BY public.distance"
        );
        let above = as_reader::<AboveRow>(sql, page.scope()).bind(page.page_id().0);
        let (allowed, own, above) = tokio::try_join!(
            self.public_links_allowed(workspace),
            async { Ok(own.fetch_all(&self.pool).await?) },
            async { Ok(above.fetch_all(&self.pool).await?) },
        )?;
        let links = own.into_iter().map(LinkRow::read);
        Ok(PagePublicLinks {
            allowed,
            above: read_all(above)?,
            items: links.collect::<Result<_, _>>()?,
            next: NoNext,
        })
    }

    /// The public links of a workspace, the newest first: a part of them. A page that
    /// the caller cannot open is not named.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn public_links(
        &self,
        scope: &Scope,
        wanted: PartOf<WorkspacePublicLinks>,
    ) -> Result<WorkspacePublicLinks, DbError> {
        scope.require(WorkspaceRole::Admin)?;
        let dead = self.dead_links_in(scope.workspace_id()).await?;
        let sql = concat!(
            readable_cte!(),
            "SELECT ",
            link_columns!(),
            ", l.page_id,
               CASE WHEN p.access_list_id IN (SELECT id FROM readable) THEN p.title END AS title,
               CASE WHEN p.access_list_id IN (SELECT id FROM readable) THEN p.icon END AS icon,
               CASE WHEN p.access_list_id IN (SELECT id FROM readable) THEN ",
            readable_level!("p.access_list_id"),
            " END AS level
               FROM public_links l JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id ",
            link_people!(),
            "WHERE l.workspace_id = $1 AND l.id < $5 AND ",
            not_over!("l"),
            " AND l.id <> ALL($7) ORDER BY l.id DESC LIMIT $6"
        );
        let rows = as_reader::<ListedRow>(sql, scope)
            .bind(part::before(wanted.after.map(|link| link.0)))
            .bind(part::limit(wanted.limit))
            .bind(dead);
        let (allowed, rows) =
            tokio::try_join!(self.public_links_allowed(scope.workspace_id()), async {
                Ok(rows.fetch_all(&self.pool).await?)
            },)?;
        let links = rows.into_iter().map(ListedRow::read);
        let links: Vec<WorkspacePublicLink> = links.collect::<Result<_, _>>()?;
        let (items, next) = part::cut(links, wanted.limit, |listed| listed.link.id);
        Ok(WorkspacePublicLinks {
            allowed,
            items,
            next,
        })
    }
}
