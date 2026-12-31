//! Which of some pages somebody can open, for whoever is told their ids.

use std::collections::BTreeMap;

use sqlx::PgExecutor;
use sqlx::types::Uuid;

use super::level::{as_reader, readable_cte};
use crate::{DbError, Scope};

/// Whether a page is in the tree, or in the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seen {
    Live,
    Trashed,
}

/// Those of these pages that the caller can open. One that they cannot open is missing, as one that is not there.
pub(crate) async fn pages_seen(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Seen>, DbError> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sql = concat!(
        readable_cte!(among "SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = ANY($5)"),
        "SELECT p.id, p.trashed_at IS NULL FROM pages p
          WHERE p.workspace_id = $1 AND p.id = ANY($5) AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
    );
    let found = as_reader::<(Uuid, bool)>(sql, scope).bind(ids);
    let found = found.fetch_all(conn).await?.into_iter();
    Ok(found
        .map(|(id, is_live)| (id, if is_live { Seen::Live } else { Seen::Trashed }))
        .collect())
}
