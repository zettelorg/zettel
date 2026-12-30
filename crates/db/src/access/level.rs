//! What a person may do with the pages of each access list.

use std::collections::HashMap;
use std::panic::Location;

use sqlx::Postgres;
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::QueryAs;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, UserId, WorkspaceId};

use crate::codec::decode;
use crate::{Authority, Db, DbError, Reach, Scope};

/// The highest level that somebody with `$role` ever has: a guest never has full access.
macro_rules! highest_level {
    ($role:literal) => {
        concat!("CASE WHEN ", $role, " = 'guest' THEN 30 ELSE 40 END")
    };
}
pub(crate) use highest_level;

/// The start of every statement that depends on what somebody can read: `WITH … readable AS (…)`,
/// which has a row `(id, level)` for each access list they can read, and none for the others. Join
/// it with `r.id = p.access_list_id`. Go on with a `SELECT`, or with a comma and another `WITH` query.
///
/// `$1` is the workspace, `$2` the person, `$3` the highest level that counts and `$4` where the credential
/// may go ([`reach_value`]); [`as_reader`] binds them, so a statement's own values start at `$5`.
///
/// - Someone has the highest level granted to them, to a group they are in, or to everyone, on the
///   list or on one that it inherits from.
/// - Everyone does not include guests, and a guest never has more than `edit` (30).
/// - Role and groups are read here and not taken from a `Scope`, which may be older. Someone who is
///   not a member has nothing, whatever the grants say.
/// - Inside a space there are its own list, and those of pages that add people to it. A restricted page
///   starts afresh, so it is not there, nor is what is below it.
/// - On a page that adds people a confined program has no more than `view` (10): more people read it than
///   read the space. So whoever can read a page that such a program can write can also read every page
///   that it can read.
/// - The assistant has the lists of the spaces that are open to it (`is_open!`), their restricted pages
///   included, and no list of any other space. So a page in a closed space is not there for it, whatever
///   its person can do with it.
///
/// Two things here are for the planner, which cannot tell how much a recursive query gives. `inside` is
/// asked about with `IN`: joined, it is estimated at millions of rows, and Postgres spends 0.2 s on
/// compiling the statement. And `readable` keeps its `GROUP BY`: without one it is merged into what
/// follows, and the level is computed for every page instead of every list.
///
/// **For a few pages it asks about their lists alone:** `readable_cte!(among $lists)`, where `$lists` is a query for the
/// ids of lists, with values of the statement. Whether somebody can read a list rests on that list and those that it
/// inherits from, so nothing else is looked at, however many lists the workspace has. `readable` has rows for these and no
/// others. **To the statement, a list that `$lists` leaves out is one that nobody can read.** So name every list that it
/// asks about: for what a page shows of its place that is [`lists_around`], and for the way to it [`lists_on_the_way`].
/// `tests/db/plans` asks each statement again with every list of the workspace among them, and the rows have to be the
/// same. `tests/db/access/among.rs` compares the two forms for random people.
macro_rules! readable_cte {
    () => {
        $crate::access::readable_of!("", "access_lists", "")
    };
    (among $lists:expr) => {
        $crate::access::readable_of!(
            concat!(
                "asked AS (
           SELECT l.workspace_id, l.id, l.inherits_from, l.space_id, l.page_id FROM access_lists l
            WHERE l.workspace_id = $1 AND l.id = ANY(ARRAY(",
                $lists,
                "))
           UNION
           SELECT l.workspace_id, l.id, l.inherits_from, l.space_id, l.page_id FROM asked
             JOIN access_lists l ON l.workspace_id = $1 AND l.id = asked.inherits_from
         ), "
            ),
            "asked",
            " AND g.access_list_id = ANY(ARRAY(SELECT id FROM asked))"
        )
    };
}
pub(crate) use readable_cte;

/// The list of the page `$page`, for `readable_cte!(among …)`: for a statement that asks whether it can be read, and says
/// nothing of where it is.
macro_rules! list_of {
    ($page:literal) => {
        concat!(
            "SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = ",
            $page
        )
    };
}
pub(crate) use list_of;

/// The lists that decide what the reader of the page `$page` may know of it and of where it is, for
/// `readable_cte!(among …)`: its own, that of the page above it, and that of its space.
macro_rules! lists_around {
    ($page:literal) => {
        concat!(
            "SELECT p.access_list_id FROM pages p WHERE p.workspace_id = $1 AND p.id = ",
            $page,
            "
            UNION ALL
            SELECT up.access_list_id FROM pages p JOIN pages up ON up.workspace_id = $1 AND up.id = p.parent_id
             WHERE p.workspace_id = $1 AND p.id = ",
            $page,
            "
            UNION ALL
            SELECT top.id FROM pages p
              JOIN access_lists top ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
             WHERE p.workspace_id = $1 AND p.id = ",
            $page
        )
    };
}
pub(crate) use lists_around;

/// The lists that decide what the reader of the page `$page` may know of the whole way to it, for
/// `readable_cte!(among …)`: its own, those of all pages above it, and that of its space.
macro_rules! lists_on_the_way {
    ($page:literal) => {
        concat!(
            "WITH RECURSIVE way AS (
              SELECT p.parent_id, p.access_list_id FROM pages p WHERE p.workspace_id = $1 AND p.id = ",
            $page,
            "
              UNION ALL
              SELECT up.parent_id, up.access_list_id
                FROM way JOIN pages up ON up.workspace_id = $1 AND up.id = way.parent_id
            )
            SELECT access_list_id FROM way
            UNION ALL
            SELECT top.id FROM pages p
              JOIN access_lists top ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
             WHERE p.workspace_id = $1 AND p.id = ",
            $page
        )
    };
}
pub(crate) use lists_on_the_way;

/// The rule of [`readable_cte`], which is the only one to use it, about the lists that are in `$lists`. `$before` makes
/// that, unless it is the table, and `$on_these` is what says of a grant `g` that it is on one of them.
macro_rules! readable_of {
    ($before:expr, $lists:literal, $on_these:literal) => {
        concat!(
            "WITH RECURSIVE ",
            $before,
            "me AS (
           SELECT m.role FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = $2
         ), granted AS (
           SELECT g.access_list_id AS id, g.level FROM access_grants g
            WHERE g.workspace_id = $1 AND g.user_id = $2",
            $on_these,
            "
           UNION ALL
           SELECT g.access_list_id, g.level
             FROM group_members gm
             JOIN access_grants g ON g.workspace_id = $1 AND g.group_id = gm.group_id",
            $on_these,
            "
            WHERE gm.workspace_id = $1 AND gm.user_id = $2
           UNION ALL
           SELECT g.access_list_id, g.level FROM access_grants g
            WHERE g.workspace_id = $1 AND g.user_id IS NULL AND g.group_id IS NULL",
            $on_these,
            "
              AND EXISTS (SELECT 1 FROM me WHERE me.role <> 'guest')
         ), mine AS (
           SELECT id, level FROM granted
           UNION
           SELECT l.id, mine.level FROM mine
             JOIN ",
            $lists,
            " l ON l.workspace_id = $1 AND l.inherits_from = mine.id
         ), inside AS (
           SELECT l.id, FALSE AS adds_people FROM ",
            $lists,
            " l
            WHERE l.workspace_id = $1 AND l.space_id = ANY($4::uuid[]) AND l.page_id IS NULL
           UNION
           SELECT l.id, TRUE FROM inside
             JOIN ",
            $lists,
            " l ON l.workspace_id = $1 AND l.inherits_from = inside.id
         ), open_to_assistant AS (
           SELECT l.id FROM ",
            $lists,
            " l
             JOIN spaces s ON s.workspace_id = $1 AND s.id = l.space_id
            WHERE l.workspace_id = $1 AND ",
            $crate::access::for_assistant!(),
            " AND ",
            $crate::assistant::is_open!("s"),
            "
         ), readable AS (
           SELECT mine.id, LEAST(max(mine.level), $3::smallint,
                    ",
            $crate::access::highest_level!("me.role"),
            ",
                    CASE WHEN mine.id IN (SELECT id FROM inside WHERE adds_people)
                         THEN 10 ELSE 40 END)::smallint AS level
             FROM mine CROSS JOIN me
            WHERE ",
            $crate::access::goes_everywhere!(),
            " OR mine.id IN (SELECT id FROM inside)
               OR mine.id IN (SELECT id FROM open_to_assistant)
            GROUP BY mine.id, me.role
         ) "
        )
    };
}
pub(crate) use readable_of;

/// Whether the credential of a statement that begins with [`readable_cte`] goes wherever its person may:
/// it is that of a person at a browser, or of a program for the whole workspace. See [`reach_value`].
macro_rules! goes_everywhere {
    () => {
        "$4::uuid[] IS NULL"
    };
}
pub(crate) use goes_everywhere;

/// Whether it is the assistant's, which is confined to no space by name. See [`reach_value`].
macro_rules! for_assistant {
    () => {
        "cardinality($4::uuid[]) = 0"
    };
}
pub(crate) use for_assistant;

/// The account that `$id` names, joined as `$alias`, in a statement that begins with [`readable_cte`] and says
/// who did something: who made a page, edited it last or put it in the trash.
///
/// The assistant is told of nobody. What it reads goes to a provider of language models, and nobody was asked
/// about that but its person. So for it no account is there, and with it neither a name nor an id: a
/// statement that names somebody joins them through this, and has nothing to decide. [`names_people`] says
/// the same outside of a statement.
macro_rules! named {
    ($alias:literal, $id:literal) => {
        concat!(
            " LEFT JOIN users ",
            $alias,
            " ON ",
            $alias,
            ".id = ",
            $id,
            " AND (",
            $crate::access::for_assistant!(),
            ") IS NOT TRUE "
        )
    };
}
pub(crate) use named;

/// The id of an account as a column of such a statement, by the same rule: nothing for the assistant. A
/// statement selects the id of whoever did something through this, also beside a join by [`named`], so that it
/// says itself that the id is withheld, and not only whatever reads the row.
macro_rules! account {
    ($id:literal) => {
        concat!(
            "CASE WHEN (",
            $crate::access::for_assistant!(),
            ") IS NOT TRUE THEN ",
            $id,
            " END"
        )
    };
}
pub(crate) use account;

/// Whether somebody with this reach is told who people are: by a name, or by the id of an account. Everybody
/// is but the assistant, as [`named`] has it in a statement.
pub(crate) fn names_people(reach: Reach) -> bool {
    match reach {
        Reach::Workspace | Reach::Space(_) => true,
        Reach::OpenToAssistant => false,
    }
}

/// Where a credential may go, as the `$4` of [`readable_cte`]: the spaces that it is confined to by name.
/// `NULL` if it is confined to none; the one space of a program that is for one; and no space at all for the
/// assistant, which is confined to the spaces that are open to it, as the database knows them at that
/// moment. Only this function writes it, and only [`goes_everywhere`] and [`for_assistant`] read it.
fn reach_value(reach: Reach) -> Option<Vec<Uuid>> {
    match reach {
        Reach::Workspace => None,
        Reach::Space(space) => Some(vec![space.0]),
        Reach::OpenToAssistant => Some(Vec::new()),
    }
}

/// The level on a list that is known to be in `readable`, in a statement that has thousands of rows.
///
/// A join with `readable` says the same. But Postgres cannot tell how many lists that has, nor, before the
/// first `ANALYZE`, how many pages there are, and it may compare each page with each list. This looks the
/// list up, in a table per level that is made once, whatever the planner expects.
macro_rules! readable_level {
    ($list:literal) => {
        concat!(
            "CASE WHEN ",
            $list,
            " IN (SELECT id FROM readable WHERE level = 40) THEN 40
                  WHEN ",
            $list,
            " IN (SELECT id FROM readable WHERE level = 30) THEN 30
                  WHEN ",
            $list,
            " IN (SELECT id FROM readable WHERE level = 20) THEN 20
                  ELSE 10 END::smallint"
        )
    };
}
pub(crate) use readable_level;

/// Whether the caller of a statement that begins with [`readable_cte`] has `$level` or more on the list `$list`: false
/// for a list that they cannot read, and for none.
///
/// It looks the list up in a table that is made once. A join with `readable` says the same, but Postgres cannot tell how
/// many lists that has. With one plan for all values, which it makes for a statement that runs often, it has read every
/// page of a workspace that way to say something about a single one.
macro_rules! has_level {
    ($list:literal, $level:literal) => {
        concat!(
            "(",
            $list,
            " IN (SELECT id FROM readable WHERE level >= ",
            $level,
            ")) IS TRUE"
        )
    };
}
pub(crate) use has_level;

/// A statement that begins with [`readable_cte`], for what the caller sees now: a member, or a program
/// that acts for one.
#[track_caller]
pub(crate) fn as_reader<T>(
    sql: &'static str,
    scope: &Scope,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    let reach = reach_value(scope.reach());
    as_member(sql, scope.workspace_id(), scope.user_id(), scope.ceiling()).bind(reach)
}

/// The same for somebody who does not call, and so is confined to nothing: whoever made an invite, for
/// example.
#[track_caller]
pub(crate) fn as_person<T>(
    sql: &'static str,
    workspace: WorkspaceId,
    person: UserId,
    ceiling: AccessLevel,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    as_member(sql, workspace, person, ceiling).bind(reach_value(Reach::Workspace))
}

/// The same for the assistant of `person`, whoever asks: what it would be given for them at this moment, which
/// is what they can read in the spaces that are open to it. Whoever decides what may go to a provider asks
/// this way, and not as the person, who reads more.
#[track_caller]
pub(crate) fn as_assistant_of<T>(
    sql: &'static str,
    workspace: WorkspaceId,
    person: UserId,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    let ceiling = Authority::Assistant.ceiling();
    as_member(sql, workspace, person, ceiling).bind(reach_value(Reach::OpenToAssistant))
}

/// Where a statement was asked that begins with [`readable_cte`], for whoever listens at this level. By it the test in
/// `tests/db/plans` knows that it has tried every one.
const ASKED: &str = "zettel_db::asked";

/// Without the reach, which each caller has to add.
#[track_caller]
fn as_member<T>(
    sql: &'static str,
    workspace: WorkspaceId,
    person: UserId,
    ceiling: AccessLevel,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    let at = Location::caller();
    tracing::trace!(target: ASKED, at = %format_args!("{}:{}", at.file(), at.line()));
    sqlx::query_as(sql)
        .bind(workspace.0)
        .bind(person.0)
        .bind(ceiling.as_i16())
}

/// The access lists that one member can read, with their level on each, at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadableLists(HashMap<AccessListId, AccessLevel>);

impl ReadableLists {
    /// Lists that somebody can view.
    #[cfg(test)]
    pub(crate) fn of(lists: impl IntoIterator<Item = AccessListId>) -> Self {
        let lists = lists.into_iter().map(|list| (list, AccessLevel::View));
        Self(lists.collect())
    }

    /// What the member may do with the pages of `list`; `None` if they cannot see them.
    #[must_use]
    pub fn level(&self, list: AccessListId) -> Option<AccessLevel> {
        self.0.get(&list).copied()
    }

    /// All of them, in no order.
    pub fn iter(&self) -> impl Iterator<Item = AccessListId> {
        self.0.keys().copied()
    }
}

impl Db {
    /// Every list the caller can read. Empty for someone who has left since they entered.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn readable_lists(&self, scope: &Scope) -> Result<ReadableLists, DbError> {
        let rows: Vec<(Uuid, i16)> = as_reader(
            concat!(readable_cte!(), "SELECT id, level FROM readable"),
            scope,
        )
        .fetch_all(&self.pool)
        .await?;
        let lists = rows
            .into_iter()
            .map(|(list, level)| Ok((AccessListId(list), decode(level)?)));
        lists.collect::<Result<_, DbError>>().map(ReadableLists)
    }
}
