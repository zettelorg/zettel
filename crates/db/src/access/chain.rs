//! From an access list up to the one that stands alone.

/// `chain AS (…)`: the list `$list` of the workspace `$1`, at the distance 0, and every one that it adds to,
/// directly or not. For after a `WITH RECURSIVE`.
///
/// It says nothing about who asks. What goes in an answer has to be checked with `readable_cte!`.
macro_rules! chain_cte {
    ($list:literal) => {
        concat!(
            "chain AS (
               SELECT l.id, l.inherits_from, l.page_id, l.space_id, 0 AS distance FROM access_lists l
                WHERE l.workspace_id = $1 AND l.id = ",
            $list,
            "
               UNION ALL
               SELECT l.id, l.inherits_from, l.page_id, l.space_id, c.distance + 1
                 FROM chain c
                 JOIN access_lists l ON l.workspace_id = $1 AND l.id = c.inherits_from
             )"
        )
    };
}
pub(crate) use chain_cte;
