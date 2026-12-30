//! What search asks the database: whoever fills an index what is on the pages, and whoever searches one
//! whether a page that was found may be shown.
//!
//! An index is behind the database, and it is the database that decides who may read what. So nothing about a
//! page leaves this server on the word of the index: [`Confirmed`] and [`FoundPage`] come from here, for a
//! reader and at one moment.

mod check;
mod feed;
mod moves;
mod own;
mod reader;
mod rebuild;
mod shown;

use uuid::Uuid;
use zettel_api::PageId;

pub use check::{Confirmed, PageFilters};
pub use feed::{PageToIndex, PagesToIndex, SearchVersion};
pub(crate) use moves::Moves;
pub use moves::{Differs, Mark, Moved};
pub use own::MOST as MOST_OWN_CHANGES;
#[cfg(test)]
pub(crate) use reader::tests::looked_at;
pub use reader::{OwnPage, Searcher};
pub use shown::FoundPage;

use crate::DbError;
use crate::write::WorkspaceTx;

/// Has search read these pages again, after a change that is not in their own rows, such as a tag. Whatever
/// changes in a row of `pages` does so by itself: see the trigger `pages_new_search_version`.
///
/// # Errors
///
/// Fails if the query fails.
pub async fn touch_search(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE pages SET search_version = gen_random_uuid() WHERE workspace_id = $1 AND id = ANY($2)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(uuids(pages))
    .execute(tx.conn())
    .await?;
    Ok(())
}

fn uuids(pages: &[PageId]) -> Vec<Uuid> {
    pages.iter().map(|page| page.0).collect()
}

#[cfg(test)]
#[path = "touch_tests.rs"]
mod touch_tests;
