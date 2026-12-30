//! The first pages directly below one page, and how many there are: what whoever reads that page is told of the tree.

use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{PageId, Subpage, SubpageCount, Subpages};

use super::rows::{count, most_counted, pages_below};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::{DbError, Scope};

/// The first `$7` pages below `$5`. Each row has how many there are in all, up to `$6`.
const FIRST: &str = concat!(
    readable_cte!(),
    "SELECT k.id, k.title, (SELECT count(*) FROM (SELECT 1 FROM ",
    pages_below!("$5"),
    " LIMIT $6) counted)::int AS subpages FROM ",
    pages_below!("$5"),
    " ORDER BY k.position LIMIT $7"
);

#[derive(FromRow)]
struct Row {
    id: Uuid,
    title: String,
    subpages: i32,
}

/// The pages directly below `page` that the caller can read, but for those in the trash. None for somebody who cannot
/// open `page` itself, if they can open none of those.
pub(in crate::tree) async fn subpages(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
) -> Result<Subpages, DbError> {
    let rows = as_reader::<Row>(FIRST, scope)
        .bind(page.0)
        .bind(most_counted())
        .bind(i32::from(Subpages::MAX_SHOWN));
    let rows = rows.fetch_all(conn).await?;
    // Without a row there is no page to count.
    let all = rows.first().map(|row| count(row.subpages)).transpose()?;
    let pages = rows.into_iter().map(|row| {
        Ok(Subpage {
            id: PageId(row.id),
            title: decode(row.title)?,
        })
    });
    Ok(Subpages {
        count: all.unwrap_or(SubpageCount::MIN),
        pages: pages.collect::<Result<_, DbError>>()?,
    })
}
