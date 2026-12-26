//! Long lists come in parts.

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
