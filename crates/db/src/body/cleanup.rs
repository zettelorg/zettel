//! Deleting what no browser needs any more.

use super::Writer;
use crate::stub::not_built;
use crate::{Db, DbError};

impl Db {
    /// Deletes up to 5,000 entries that are older than 7 days and either in the snapshot, or of an older
    /// document that was not kept as damaged; then the client ids of older documents without entries. Returns
    /// how many entries there were: at 0 nothing is left to do.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn clean_log(&self, _writer: &Writer) -> Result<u64, DbError> {
        not_built()
    }
}
