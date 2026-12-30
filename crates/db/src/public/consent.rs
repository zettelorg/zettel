//! Nothing becomes public without somebody saying so.
//!
//! A public link shows what is below its page. So a page that is put there can be read by anybody, though no access list
//! has changed. Whatever puts a page in a place asks before and after whether a link shows it there, and somebody has to
//! have agreed to the difference: a person, not a program.
//!
//! The switch of the server makes no difference here: links that rest while it is off open the page once it is on again.

use zettel_api::{AccessLevel, ApiErrorCode, PageId, PublicReach};

use super::shown::shows_page_cte;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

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

impl WorkspaceTx {
    /// Whether a public link shows this page together with what is below it now. One for the page alone does not count:
    /// the pages below it would become public.
    pub(crate) async fn publicity(&mut self, page: PageId) -> Result<Publicity, DbError> {
        let is_public: bool = sqlx::query_scalar(concat!(
            "WITH RECURSIVE ",
            shows_page_cte!("$2"),
            " SELECT EXISTS (SELECT 1 FROM public WHERE has_below)"
        ))
        .bind(self.scope().workspace_id().0)
        .bind(page.0)
        .fetch_one(self.conn())
        .await?;
        Ok(if is_public {
            Publicity::Public
        } else {
            Publicity::NotPublic
        })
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
        let now = self.publicity(page).await?;
        if now != before {
            self.tell_marks(&[(page, PublicReach::PageAndBelow)])
                .await?;
        }
        if before == Publicity::Public || now == Publicity::NotPublic {
            Ok(())
        } else if level < AccessLevel::Full {
            Err(Refusal::PUBLIC_TAKES_FULL.into())
        } else if self.scope().agrees_to_publish() {
            Ok(())
        } else {
            Err(Refusal::WOULD_BE_PUBLIC.into())
        }
    }
}
