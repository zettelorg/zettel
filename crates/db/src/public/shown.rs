//! What a public link shows, as the beginning of a statement.

/// Whether the link `$link` has not come to its date. One that has opens nothing and marks nothing, also while
/// its row is still there.
macro_rules! not_over {
    ($link:literal) => {
        concat!(
            "(",
            $link,
            ".ends_at IS NULL OR ",
            $link,
            ".ends_at > now())"
        )
    };
}
pub(crate) use not_over;

/// `WITH … good AS (…)`: the links of the workspace `$1` that somebody answers for now, of those that `$2` keeps.
/// `$3` is full access and `$4` `NULL`, as `as_person` binds them.
///
/// **This is the rule, and it is nowhere else:** whoever keeps the link has full access to its page, their account is
/// enabled, the page is not in the trash, and the link has not come to its date. What they can do is worked out by
/// `readable_cte!`, like for everybody. What a visitor reads begins with it, and a link that is not among these is
/// taken away (`ends.rs`).
macro_rules! good_links_cte {
    () => {
        concat!(
            $crate::access::readable_cte!(),
            ", good AS (
               SELECT l.id, l.page_id, l.shows, l.secret_sha256, p.access_list_id
                 FROM public_links l
                 JOIN workspaces w ON w.id = $1 AND w.public_links AND w.deleted_at IS NULL
                 JOIN users u ON u.id = l.kept_by AND u.disabled_at IS NULL
                 JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id AND p.trashed_at IS NULL
                 JOIN readable r ON r.id = p.access_list_id AND r.level = 40
                WHERE l.workspace_id = $1 AND l.kept_by = $2 AND ",
            $crate::public::not_over!("l"),
            ")"
        )
    };
}
pub(super) use good_links_cte;

/// `WITH … link AS (…), lists AS (…)`: the link that a visitor holds, if it is good now, and the access lists
/// whose pages it shows. Go on with a comma and another `WITH` query, or with a `SELECT`.
///
/// `$1` is the workspace, `$2` who keeps the link, `$3` full access and `$4` `NULL`, as `as_person` binds them;
/// `$5` is the link and `$6` the hash of its secret. A statement's own values start at `$7`.
///
/// - `link` has one row or none: `page_id`, `access_list_id` and `has_below`. None if it is not a good link
///   (`good_links_cte!`), or has another secret by now.
/// - `lists` has the list of the page, and those that add people to it, directly or not. A restricted page has
///   one that stands alone, so it is not there, nor is any list below it.
macro_rules! visited_cte {
    () => {
        concat!(
            $crate::public::shown::good_links_cte!(),
            ", link AS MATERIALIZED (
               SELECT page_id, access_list_id, shows = 'page_and_below' AS has_below FROM good
                WHERE id = $5 AND secret_sha256 = $6
             ), lists AS (
               SELECT access_list_id AS id FROM link
               UNION
               SELECT l.id FROM lists
                 JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = lists.id
             )"
        )
    };
}
pub(super) use visited_cte;

/// The same, and `up AS (…)`: from each page of `$pages`, an array of ids, up to the page of the link. Then
/// `shown AS (…)` has the ids of those that the link shows.
///
/// It goes up only through pages that are shown themselves, so it ends below one that is restricted or in the
/// trash, and never gets to the page of the link. `begin` is the page that it began at.
macro_rules! shown_cte {
    ($pages:literal) => {
        concat!(
            $crate::public::shown::visited_cte!(),
            ", up AS (
               SELECT p.id AS begin, p.id, p.parent_id, 0 AS distance FROM link
                 JOIN pages p ON p.workspace_id = $1 AND p.id = ANY(",
            $pages,
            ")
                WHERE (link.has_below OR p.id = link.page_id) AND p.trashed_at IS NULL
                  AND p.access_list_id IN (SELECT id FROM lists)
               UNION ALL
               SELECT up.begin, p.id, p.parent_id, up.distance + 1 FROM up
                 JOIN pages p ON p.workspace_id = $1 AND p.id = up.parent_id
                WHERE up.id NOT IN (SELECT page_id FROM link) AND p.trashed_at IS NULL
                  AND p.access_list_id IN (SELECT id FROM lists)
             ), shown AS (
               SELECT begin AS id FROM up WHERE id IN (SELECT page_id FROM link)
             ) "
        )
    };
}
pub(super) use shown_cte;

/// `above AS (…), public AS (…)`: the pages whose public links show the live page `$page` of the workspace `$1`,
/// as `(page_id, distance, has_below)`, for the people of the workspace. For after a `WITH RECURSIVE`.
///
/// A page is there once, however many links it has: `has_below` is whether one of those that show `$page` shows
/// what is below their page.
///
/// It says nothing about who asks, and names pages that they may not open. `$page` may be a column of the statement
/// around it, such as `p.id`: nothing in here is called `p`.
macro_rules! shows_page_cte {
    ($page:literal) => {
        concat!(
            "above AS (
               SELECT up.id, up.parent_id, 0 AS distance FROM pages up
                WHERE up.workspace_id = $1 AND up.trashed_at IS NULL AND up.id = ",
            $page,
            "
               UNION ALL
               SELECT up.id, up.parent_id, above.distance + 1 FROM above
                 JOIN pages up ON up.workspace_id = $1 AND up.id = above.parent_id
                WHERE NOT EXISTS (SELECT 1 FROM access_lists l
                                   WHERE l.workspace_id = $1 AND l.page_id = above.id AND l.inherits_from IS NULL)
             ), public AS (
               SELECT l.page_id, above.distance, bool_or(l.shows = 'page_and_below') AS has_below FROM above
                 JOIN public_links l ON l.workspace_id = $1 AND l.page_id = above.id
                WHERE (above.distance = 0 OR l.shows = 'page_and_below') AND ",
            $crate::public::not_over!("l"),
            " GROUP BY l.page_id, above.distance
             )"
        )
    };
}
pub(crate) use shows_page_cte;
