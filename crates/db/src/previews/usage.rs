//! How much a server fetches, for its admins.

use sqlx::FromRow;
use time::Date;
use uuid::Uuid;
use zettel_api::{LinkPreviewLine, LinkPreviewUse, UserId, WorkspaceId};

use crate::codec::decode;
use crate::{Db, DbError, InstanceAdmin};

/// The most lines that are shown. The API says so too, at [`LinkPreviewUse`].
const LINES: i64 = 1000;

#[derive(FromRow)]
struct LineRow {
    day: Date,
    user_id: Uuid,
    display_name: String,
    workspace_id: Uuid,
    workspace_name: String,
    made: i32,
    failed: i32,
    not_allowed: i32,
    kib: i64,
}

impl TryFrom<LineRow> for LinkPreviewLine {
    type Error = DbError;

    fn try_from(row: LineRow) -> Result<Self, DbError> {
        Ok(Self {
            day: row.day.into(),
            user_id: UserId(row.user_id),
            display_name: decode(row.display_name)?,
            workspace_id: WorkspaceId(row.workspace_id),
            workspace_name: decode(row.workspace_name)?,
            made: decode(row.made)?,
            failed: decode(row.failed)?,
            not_allowed: decode(row.not_allowed)?,
            kib: decode(row.kib)?,
        })
    }
}

impl Db {
    /// What was fetched for whom in the last 90 days, the latest first.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn preview_use(&self, _: &InstanceAdmin) -> Result<LinkPreviewUse, DbError> {
        let waiting = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM link_previews p
               JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL WHERE p.state = 'waiting'",
        );
        let lines = sqlx::query_as::<_, LineRow>(
            "SELECT l.day, l.user_id, u.display_name, l.workspace_id, w.name AS workspace_name,
                    l.made, l.failed, l.not_allowed, least((l.bytes + 1023) / 1024, 4294967295) AS kib
               FROM link_preview_use l
               JOIN users u ON u.id = l.user_id
               JOIN workspaces w ON w.id = l.workspace_id AND w.deleted_at IS NULL
              ORDER BY l.day DESC, l.bytes DESC, l.workspace_id, l.user_id LIMIT $1",
        );
        let (waiting, lines) = tokio::try_join!(
            waiting.fetch_one(&self.pool),
            lines.bind(LINES).fetch_all(&self.pool)
        )?;
        let lines = lines.into_iter().map(LinkPreviewLine::try_from);
        Ok(LinkPreviewUse {
            waiting: decode(waiting)?,
            lines: lines.collect::<Result<_, _>>()?,
        })
    }
}
