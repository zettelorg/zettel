//! The files of pages. A row in `files` belongs to one page, and several of them may share the bytes, inside
//! one workspace only.
//!
//! The bytes are written and read in chunks, each by a statement of its own. Nothing holds a transaction or
//! a connection from one chunk to the next, however slow the other end is.
//!
//! **Nobody learns that a workspace has the same bytes already.** They are stored once, but whoever sends
//! them again waits as long, needs as much room and gets the same answer as for bytes that nobody has.
//!
//! **A file stays as long as its page.** Nobody deletes one because the page does not show it any more: an older version
//! may, and it can be restored. Whoever wants to delete such files has to look for them in what is on the page now, in its
//! log and its damaged documents, and in `page_revision.blocks` of every version that is kept.
//!
//! **Bytes are deleted later than what they belong to**, however that goes: see `dropped.rs`.

mod ahead;
mod attach;
mod dropped;
mod incoming;
mod inspect;
mod pg_chunks;
mod read;
mod store;
mod upload;

use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};
use zettel_api::{ApiErrorCode, PageId};

pub(crate) use incoming::Purpose;
pub(crate) use pg_chunks::CHUNKS_AT_ONCE;
pub(crate) use upload::{NewFile, put_on_pages};

pub(crate) use ahead::put_on_new_page;
pub use ahead::{NoPageYet, WaitsForPage};
pub use incoming::{Announced, DEAD_AFTER, Incoming, LEAST_SPEED};
pub use inspect::{BlobDamage, BlobState, FilePlace, KeptBlob, NamedBlob};
pub use read::FileOnPage;
pub(crate) use read::{FileRow, ServedRow};
pub use store::{BlobRef, BlobStore, ByteRange, CHUNK_BYTES, PutError, Sha256Hash, Stored};
pub use upload::{OnPage, Upload};

/// How many files a page may have. Whoever puts some there in another way than those in here has to ask
/// for room as well.
pub const MOST_ON_A_PAGE: i64 = 2000;

impl Refusal {
    pub const PAGE_IS_FULL: Self = Self::new(
        ApiErrorCode::Conflict,
        "a page can have 2,000 files, and this one has no room for more",
    );
}

/// Fails unless `more` files fit on a page. Looks at no more than there may be: in this order they are read from
/// the index of the page, where Postgres would otherwise think that reading all files there are is as quick.
async fn check_page(tx: &mut WorkspaceTx, page: PageId, more: usize) -> Result<(), DbError> {
    let fits: bool = sqlx::query_scalar(
        "SELECT count(*) + $2 <= $3 FROM (SELECT 1 FROM files WHERE page_id = $1
                                             ORDER BY page_id, id LIMIT $3) AS there",
    )
    .bind(page.0)
    .bind(i64::try_from(more).unwrap_or(i64::MAX / 2))
    .bind(MOST_ON_A_PAGE)
    .fetch_one(tx.conn())
    .await?;
    if fits {
        Ok(())
    } else {
        Err(Refusal::PAGE_IS_FULL.into())
    }
}
