//! The trash: what is in it, how pages get there, and how they come back.

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AccessLevel, PageId, RestorePlace, TrashedPage};

use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tenancy::person;
use crate::{Db, DbError, Scope};

/// `can_go_back`: it is what was put in the trash, and what it was in is still there. The partial index
/// on `trash_root_id` serves this, and a page has a root exactly if it is in the trash.
const TRASH: &str = concat!(
    readable_cte!(),
    "SELECT p.id, p.title, p.icon, r.level, p.trashed_at, p.trashed_by,
            trasher.display_name AS trasher_name,
            p.trash_root_id = p.id AND (p.parent_id IS NULL OR above.trashed_at IS NULL) AS can_go_back
       FROM pages p JOIN readable r ON r.id = p.access_list_id
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN users trasher ON trasher.id = p.trashed_by
      WHERE p.workspace_id = $1 AND p.trash_root_id IS NOT NULL
        AND (p.trash_root_id = p.id OR above.id IS NULL
             OR above.access_list_id NOT IN (SELECT id FROM readable))
      ORDER BY p.trashed_at DESC, p.id LIMIT 500"
);

#[derive(FromRow)]
struct TrashRow {
    id: Uuid,
    title: String,
    icon: Option<String>,
    level: i16,
    trashed_at: OffsetDateTime,
    trashed_by: Option<Uuid>,
    trasher_name: Option<String>,
    can_go_back: bool,
}

impl TryFrom<TrashRow> for TrashedPage {
    type Error = DbError;

    fn try_from(row: TrashRow) -> Result<Self, DbError> {
        let level: AccessLevel = decode(row.level)?;
        let restore = if level < AccessLevel::Edit {
            RestorePlace::NotAllowed
        } else if row.can_go_back {
            RestorePlace::Original
        } else {
            RestorePlace::Choose
        };
        Ok(Self {
            id: PageId(row.id),
            title: decode(row.title)?,
            icon: row.icon.map(decode).transpose()?,
            at: row.trashed_at.into(),
            by: person(row.trashed_by, row.trasher_name)?,
            level,
            restore,
        })
    }
}

impl Db {
    /// What the caller can see of the trash, newest first and at most 500 pages: those that somebody put
    /// there, and those that went along with a page that the caller cannot see.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn trash(&self, scope: &Scope) -> Result<Vec<TrashedPage>, DbError> {
        let rows = as_reader::<TrashRow>(TRASH, scope);
        let rows = rows.fetch_all(&self.pool).await?;
        rows.into_iter().map(TrashedPage::try_from).collect()
    }
}
