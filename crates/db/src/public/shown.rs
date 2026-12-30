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
/// It goes up through live pages only: nothing is public by a page in the trash. Nothing live is below one of those, but
/// no constraint says so, and all rules about what is public have to agree on it.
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
                 JOIN pages up ON up.workspace_id = $1 AND up.id = above.parent_id AND up.trashed_at IS NULL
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

/// Whether a public link shows the page `$page`, as `shows_page_cte!` has it, as a value in a statement. In a workspace
/// without such links, which is most of them, it asks about no page.
macro_rules! is_public {
    ($page:literal) => {
        concat!(
            "CASE WHEN (SELECT EXISTS (SELECT 1 FROM public_links WHERE workspace_id = $1))
                  THEN (WITH RECURSIVE ",
            $crate::public::shows_page_cte!($page),
            " SELECT EXISTS (SELECT 1 FROM public)) ELSE FALSE END"
        )
    };
}
pub(crate) use is_public;

/// `marked AS (…)`: the live pages that links show, as `(id, access_list_id, has_below)`, from the page of each link
/// down to those that are restricted. For after a `WITH RECURSIVE`, in the workspace `$1`.
///
/// `$links` is what to select the links from: `(page_id, has_below)` by the name of `l`. Whether a link has come to its
/// date is for whoever names it. A page can be there twice, with and without what is below it.
///
/// This is `shows_page_cte!` the other way round, for many pages at once. `tests/db/tree/worlds.rs` compares the two.
///
/// The restricted pages are looked up in a table that is made once: they are few, and to ask about each page by itself
/// took a third of the time.
macro_rules! marked_cte {
    ($links:expr) => {
        concat!(
            "marked AS (
               SELECT m.id, m.access_list_id, l.has_below FROM ",
            $links,
            " JOIN pages m ON m.workspace_id = $1 AND m.id = l.page_id AND m.trashed_at IS NULL
               UNION
               SELECT m.id, m.access_list_id, TRUE FROM marked
                 JOIN pages m ON m.workspace_id = $1 AND m.parent_id = marked.id AND m.trashed_at IS NULL
                WHERE marked.has_below
                  AND (m.id IN (SELECT a.page_id FROM access_lists a
                                 WHERE a.workspace_id = $1 AND a.page_id IS NOT NULL AND a.inherits_from IS NULL))
                      IS NOT TRUE
             )"
        )
    };
}
pub(crate) use marked_cte;

/// `marked AS (…), public_pages AS (…)`: the ids of all live pages of the workspace `$1` that a public link shows, for
/// the people of the workspace. For after a `WITH RECURSIVE`.
///
/// It costs as much as there are such pages, and next to nothing without links. So it is for a statement about
/// thousands of pages, and `shows_page_cte!` for one about a few. Like that one it names pages that whoever asks may
/// not open.
///
/// `GROUP BY` is for the planner. It cannot tell how much `marked` gives, and expects so much of it with many links
/// that it would not make a table to look the pages up in, but read all of them again for each page that is asked about.
macro_rules! public_pages_cte {
    () => {
        concat!(
            $crate::public::marked_cte!(concat!(
                "(SELECT pl.page_id, pl.shows = 'page_and_below' AS has_below FROM public_links pl
                   WHERE pl.workspace_id = $1 AND ",
                $crate::public::not_over!("pl"),
                ") l"
            )),
            ", public_pages AS MATERIALIZED (SELECT id FROM marked GROUP BY id)"
        )
    };
}
pub(crate) use public_pages_cte;
