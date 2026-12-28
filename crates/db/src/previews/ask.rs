//! Asking for a preview, for the first time or once more.

use sha2::{Digest as _, Sha256};
use zettel_api::{AccessLevel, ApiErrorCode, LinkHref, LinkPreview, LinkPreviewId, PageId};

use super::read::PreviewRow;
use crate::tree::announce_changed;
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope};

/// How many previews a page may have.
pub const MOST_ON_A_PAGE: i64 = 500;

/// How many may wait for one person, and for everybody. Each takes some seconds.
const WAITING_FOR_ONE: i64 = 20;
const WAITING_IN_ALL: i64 = 200;

impl Refusal {
    pub const TOO_MANY_PREVIEWS: Self = Self::new(
        ApiErrorCode::Conflict,
        "a page can have previews of 500 links, and this one has no room for more",
    );
}

/// What came of asking.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum AskedPreview {
    /// The server is going to fetch it, or was already.
    Waits(LinkPreview),
    /// Too many wait. Nothing was stored.
    TooMany,
}

impl Db {
    /// Has the server fetch what `href` leads to, for whoever edits `page`. One that waits already goes on waiting.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and [`Refusal::TOO_MANY_PREVIEWS`]. Otherwise
    /// fails if a query fails.
    pub async fn ask_for_preview(
        &self,
        scope: &Scope,
        page: PageId,
        href: &LinkHref,
    ) -> Result<AskedPreview, DbError> {
        let asked = retry(|| self.ask_for_preview_once(scope, page, href)).await?;
        self.previews_due.notify_one();
        Ok(asked)
    }

    async fn ask_for_preview_once(
        &self,
        scope: &Scope,
        page: PageId,
        href: &LinkHref,
    ) -> Result<AskedPreview, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        let (workspace, sha256) = (scope.workspace_id().0, Sha256::digest(href.as_str()));
        let (is_there, is_waiting, on_the_page): (bool, bool, i64) = sqlx::query_as(
            "SELECT coalesce(bool_or(href_sha256 = $3), FALSE),
                    coalesce(bool_or(href_sha256 = $3 AND state = 'waiting'), FALSE), count(*)
               FROM link_previews WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(workspace)
        .bind(page.0)
        .bind(&sha256[..])
        .fetch_one(tx.conn())
        .await?;
        if !is_there && on_the_page >= MOST_ON_A_PAGE {
            return Err(Refusal::TOO_MANY_PREVIEWS.into());
        }
        if !is_waiting {
            let (own, all): (i64, i64) = sqlx::query_as(
                "SELECT count(*) FILTER (WHERE p.asked_by = $1), count(*) FROM link_previews p
                   JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
                  WHERE p.state = 'waiting'",
            )
            .bind(scope.user_id().0)
            .fetch_one(tx.conn())
            .await?;
            if own >= WAITING_FOR_ONE || all >= WAITING_IN_ALL {
                return Ok(AskedPreview::TooMany);
            }
        }
        let row: PreviewRow = sqlx::query_as(
            "INSERT INTO link_previews AS p (workspace_id, id, page_id, href, href_sha256, state, asked_by)
             VALUES ($1, $2, $3, $4, $5, 'waiting', $6)
             ON CONFLICT (page_id, href_sha256, workspace_id) DO UPDATE SET
                    state = 'waiting',
                    asked_by = CASE WHEN p.state = 'waiting' THEN p.asked_by ELSE excluded.asked_by END,
                    asked_at = CASE WHEN p.state = 'waiting' THEN p.asked_at ELSE now() END,
                    tries = CASE WHEN p.state = 'waiting' THEN p.tries ELSE 0 END
             RETURNING id, href, state, fetched_at, site, title, description, picture_id",
        )
        .bind(workspace)
        .bind(LinkPreviewId::generate().0)
        .bind(page.0)
        .bind(href.as_str())
        .bind(&sha256[..])
        .bind(scope.user_id().0)
        .fetch_one(tx.conn())
        .await?;
        if !is_waiting {
            announce_changed(&mut tx, [(page, live.list().effective())]);
        }
        tx.commit().await?;
        row.read().map(AskedPreview::Waits)
    }
}
