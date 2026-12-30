//! Long lists come in parts.
//!
//! Where a part begins is always a value, also for the first one: `id > $5`, and never `$5 IS NULL OR id > $5`. Postgres
//! has one plan for all values of a statement, and cannot begin in the middle of an index if there may be no such value.
//! It would read everything that comes before, for each part. (Where a list is sorted from all of its rows each time, as the
//! trash is, it makes no difference.)

use uuid::Uuid;

/// Where the rows by id go on that follow `last`, for `id > $n`.
pub(crate) fn after(last: Option<Uuid>) -> Uuid {
    last.unwrap_or(Uuid::nil())
}

/// The same for the newest first, for `id < $n`.
pub(crate) fn before(first: Option<Uuid>) -> Uuid {
    first.unwrap_or(Uuid::max())
}

/// How many rows to ask for: one more than a part has tells whether there is another part.
pub(crate) fn limit(size: u16) -> i32 {
    i32::from(size) + 1
}

/// Makes a part of the rows that came for [`limit`]. `place` says where the next one goes on; there is
/// none after the last part.
pub(crate) fn cut<T, Place>(
    mut rows: Vec<T>,
    size: u16,
    place: fn(&T) -> Place,
) -> (Vec<T>, Option<Place>) {
    let is_last = rows.len() <= usize::from(size);
    rows.truncate(usize::from(size));
    let next = rows.last().filter(|_| !is_last).map(place);
    (rows, next)
}
