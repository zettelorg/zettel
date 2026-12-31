//! Nothing becomes public without somebody saying so.
//!
//! A public link shows what is below its page. So a page that is put there can be read by anybody, though no access list
//! has changed. Whatever puts a page in a place asks before and after whether a link shows it there, and somebody has to
//! have agreed to the difference: a person, not a program.
//!
//! The switch of the server makes no difference here: links that rest while it is off open the page once it is on again.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{AccessLevel, ApiErrorCode, PageId, PublicReach};

use super::shown::shows_page_cte;
use crate::codec::uuids;
use crate::one_of_several::all_or_none;
use crate::write::WorkspaceTx;
use crate::{DbError, Named, Refusal};

impl Refusal {
    /// For a page that anybody could read after this, by the public link of a page above it.
    pub const WOULD_BE_PUBLIC: Self = Self::new(
        ApiErrorCode::WouldBePublic,
        "anybody with a public link could read this page then, and what is below it: only a person can agree to that, in the app. A program can choose another place",
    );

    /// The same for somebody who may not decide it.
    pub const PUBLIC_TAKES_FULL: Self = Self::new(
        ApiErrorCode::Forbidden,
        "anybody with a public link could read this page there, which takes full access to it",
    );
}

/// Whether a public link showed a page and what is below it, before something was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "`agree_to_publish` needs it after the change"]
pub(crate) enum Publicity {
    Public,
    NotPublic,
}

/// The same about several pages, asked at once.
#[derive(Debug, Default)]
#[must_use = "`agree_to_publish_all` needs it after the change"]
pub(crate) struct Publicities(BTreeSet<PageId>);

impl Publicities {
    /// For pages that no link can show, because they are in the trash.
    pub(crate) fn none() -> Self {
        Self::default()
    }

    fn of(&self, page: PageId) -> Publicity {
        if self.0.contains(&page) {
            Publicity::Public
        } else {
            Publicity::NotPublic
        }
    }
}

impl WorkspaceTx {
    /// Whether a public link shows this page together with what is below it now. One for the page alone does not count:
    /// the pages below it would become public.
    pub(crate) async fn publicity(&mut self, page: PageId) -> Result<Publicity, DbError> {
        Ok(self.publicities(&[page]).await?.of(page))
    }

    /// The same for several pages.
    pub(crate) async fn publicities(&mut self, pages: &[PageId]) -> Result<Publicities, DbError> {
        // Most workspaces have no link, and then no page is asked about.
        let public: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT asked.id FROM unnest($2::uuid[]) AS asked (id)
              WHERE CASE WHEN (SELECT EXISTS (SELECT 1 FROM public_links WHERE workspace_id = $1))
                         THEN (WITH RECURSIVE ",
            shows_page_cte!("asked.id"),
            " SELECT EXISTS (SELECT 1 FROM public WHERE has_below)) ELSE FALSE END"
        ))
        .bind(self.scope().workspace_id().0)
        .bind(uuids(pages))
        .fetch_all(self.conn())
        .await?;
        Ok(Publicities(public.into_iter().map(PageId).collect()))
    }

    /// Refuses what was done to `page` if a public link shows it now and did not `before`, unless somebody with full
    /// access to it has agreed. `level` is what the caller may do with it.
    ///
    /// Either way round, the readers of the page and of those below it are told to read them again: they are
    /// public now, or are not any more, and nothing else about them need have changed.
    pub(crate) async fn agree_to_publish(
        &mut self,
        page: PageId,
        before: Publicity,
        level: AccessLevel,
    ) -> Result<(), DbError> {
        let before = Publicities(match before {
            Publicity::Public => BTreeSet::from([page]),
            Publicity::NotPublic => BTreeSet::new(),
        });
        let agreed = self.agree_to_publish_all(&before, &[(page, level)]).await;
        agreed.map_err(DbError::about_the_only_one)
    }

    /// Refuses to put something below one of these pages if a public link shows what is there, unless somebody with full access
    /// to it has agreed. A page that the caller cannot write in is left out: nothing is put there.
    pub(crate) async fn agree_to_publish_below(&mut self, pages: &[PageId]) -> Result<(), DbError> {
        let shown = self.publicities(pages).await?;
        let mut public = Vec::new();
        for page in shown.0 {
            match self.live_page(page, AccessLevel::Edit).await {
                Ok(page) => public.push((page.page_id(), page.level())),
                Err(DbError::Refused(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let agreed = self
            .agree_to_publish_all(&Publicities::none(), &public)
            .await;
        agreed.map_err(DbError::about_the_only_one)
    }

    /// The same for several pages, each with what the caller may do with it. The refusal says which of them it is about.
    pub(crate) async fn agree_to_publish_all(
        &mut self,
        before: &Publicities,
        pages: &[(PageId, AccessLevel)],
    ) -> Result<(), DbError> {
        let ids: Vec<PageId> = pages.iter().map(|(page, _)| *page).collect();
        let now = self.publicities(&ids).await?;
        let is_new = |page: &PageId| before.of(*page) != now.of(*page);
        let marks: Vec<_> = (ids.into_iter().filter(is_new))
            .map(|page| (page, PublicReach::PageAndBelow))
            .collect();
        self.tell_marks(&marks).await?;
        let agrees = self.scope().agrees_to_publish();
        let each = pages.iter().map(|(page, level)| (*page, (*page, *level)));
        all_or_none(each, Named::Pages, |(page, level)| {
            if before.of(page) == Publicity::Public || now.of(page) == Publicity::NotPublic {
                Ok(())
            } else if level < AccessLevel::Full {
                Err(Refusal::PUBLIC_TAKES_FULL.into())
            } else if agrees {
                Ok(())
            } else {
                Err(Refusal::WOULD_BE_PUBLIC.into())
            }
        })?;
        Ok(())
    }
}
