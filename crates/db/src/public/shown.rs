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
///
/// It asks about the lists of the pages of their links alone, which are in `readable` then. `$of_these` says of a link `l`
/// whether it is asked about, and is `TRUE` for all that `$2` keeps.
macro_rules! good_links_cte {
    ($of_these:literal) => {
        concat!(
            $crate::access::readable_cte!(among concat!(
                "SELECT p.access_list_id FROM public_links l JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
                  WHERE l.workspace_id = $1 AND l.kept_by = $2 AND ",
                $of_these
            )),
            ", good AS (
               SELECT l.id, l.page_id, l.shows, l.secret_sha256, p.access_list_id
                 FROM public_links l
                 JOIN workspaces w ON w.id = $1 AND w.public_links AND w.deleted_at IS NULL
                 JOIN users u ON u.id = l.kept_by AND u.disabled_at IS NULL
                 JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id AND p.trashed_at IS NULL
                WHERE l.workspace_id = $1 AND l.kept_by = $2 AND ",
            $of_these,
            " AND ",
            $crate::access::has_level!("p.access_list_id", "40"),
            " AND ",
            $crate::public::not_over!("l"),
            ")"
        )
    };
}
pub(crate) use good_links_cte;

/// `WITH … link AS (…), lists AS (…)`: the link that a visitor holds, if it is good now, and the access lists
/// whose pages it shows. Go on with a comma and another `WITH` query, or with a `SELECT`.
///
/// `$1` is the workspace, `$2` who keeps the link, `$3` full access and `$4` `NULL`, as `as_person` binds them;
/// `$5` is the link and `$6` the hash of its secret. A statement's own values start at `$7`.
///
/// - `link` has one row or none: `page_id`, `access_list_id`, `has_below`, and `has_values` for what databases are made of.
///   None if it is not a good link (`good_links_cte!`), or has another secret by now.
/// - `lists` has the list of the page, and those that add people to it, directly or not. A restricted page has
///   one that stands alone, so it is not there, nor is any list below it.
macro_rules! visited_cte {
    () => {
        concat!(
            $crate::public::shown::good_links_cte!("l.id = $5"),
            ", link AS MATERIALIZED (
               SELECT page_id, access_list_id, shows <> 'page' AS has_below,
                      shows = 'page_below_and_values' AS has_values FROM good
                WHERE secret_sha256 = $6
             ), lists AS (
               SELECT access_list_id AS id FROM link
               UNION
               SELECT l.id FROM lists
                 JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = lists.id
             )"
        )
    };
}
pub(crate) use visited_cte;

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
pub(crate) use shown_cte;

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
///
/// Whether a page is restricted is asked as a value, which is one look into an index for each step. Asked with
/// `NOT EXISTS` it becomes a join, for which Postgres reads all access lists of the workspace, for each page again.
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
                WHERE (SELECT l.inherits_from IS NULL FROM access_lists l
                        WHERE l.workspace_id = $1 AND l.page_id = above.id) IS NOT TRUE
             ), public AS (
               SELECT l.page_id, above.distance, bool_or(l.shows <> 'page') AS has_below FROM above
                 JOIN public_links l ON l.workspace_id = $1 AND l.page_id = above.id
                WHERE (above.distance = 0 OR l.shows <> 'page') AND ",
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

/// From which page `$page` takes what is public there, if any: from the one above it, but not if it is restricted. For
/// `around` in [`public_pages_cte`], which needs it twice.
///
/// The restricted pages are looked up in a table that is made once: they are few, and the pages asked about are thousands.
macro_rules! takes_from {
    ($page:literal) => {
        concat!(
            "CASE WHEN ",
            $page,
            ".id IN (SELECT l.page_id FROM access_lists l
                      WHERE l.workspace_id = $1 AND l.page_id IS NOT NULL AND l.inherits_from IS NULL)
                  THEN NULL ELSE ",
            $page,
            ".parent_id END"
        )
    };
}
pub(crate) use takes_from;

/// `around AS (…), shown AS (…), public_pages AS (…)`: `public_pages` has the ids of all pages that a public link of the
/// workspace `$1` shows, for the people of the workspace, among those of the query `$pages` and the pages above them.
/// For after a `WITH RECURSIVE`, in a statement about thousands of pages: `is_public!` asks about one.
///
/// This is `shows_page_cte!` for many pages at once, and `tests/db/tree/worlds.rs` compares the two. Like that one it
/// names pages that whoever asks may not open.
///
/// - `around` has `$pages` and whatever is above them, each once, as far up as something can be public below it. Then
///   `shown` goes down from the links, and only there. So the cost is that of the pages that are asked about, and not
///   of all that the links show. Without links it is next to nothing.
/// - `shown` can have a page twice: `has_below` is whether what is below it is public, too.
///
/// Two things are for the planner. `OFFSET 0` has it look up the pages above one by one, and not read the whole
/// workspace for them. And it cannot tell how much `shown` gives, and expects so much of it that it would not make a
/// table to look the pages up in, but read all of it again for each page: it does with `GROUP BY`, and
/// `tree/read_tests.rs` counts that.
macro_rules! public_pages_cte {
    ($pages:literal) => {
        concat!(
            "around AS (
               SELECT here.id, ",
            $crate::public::takes_from!("here"),
            " AS takes_from FROM ",
            $pages,
            " here
                WHERE here.trashed_at IS NULL AND EXISTS (SELECT 1 FROM public_links WHERE workspace_id = $1)
               UNION
               SELECT up.id, ",
            $crate::public::takes_from!("up"),
            " FROM around CROSS JOIN LATERAL (
                 SELECT above.id, above.parent_id FROM pages above
                  WHERE above.workspace_id = $1 AND above.id = around.takes_from AND above.trashed_at IS NULL
                 OFFSET 0
               ) up
             ), shown AS (
               SELECT around.id, l.shows <> 'page' AS has_below FROM public_links l
                 JOIN around ON around.id = l.page_id
                WHERE l.workspace_id = $1 AND ",
            $crate::public::not_over!("l"),
            " UNION
               SELECT around.id, TRUE FROM shown JOIN around ON around.takes_from = shown.id
                WHERE shown.has_below
             ), public_pages AS MATERIALIZED (SELECT id FROM shown GROUP BY id)"
        )
    };
}
pub(crate) use public_pages_cte;
