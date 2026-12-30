//! How many people can read something.

use uuid::Uuid;
use zettel_api::{Audience, PageId, PublicLinksSwitch, SpaceId};

use super::{as_reader, chain_cte, lists_around, readable_cte};
use crate::codec::decode;
use crate::public::shows_page_cte;
use crate::{Db, DbError, Refusal, Scope};

/// Whoever is on a list of `chain` (see `chain_cte`): each person once, by whatever way they are on it, whether
/// they are a guest, and what they may do, by the same rule as `readable_cte`. Also somebody whose account is disabled: whoever shares a page with one colleague
/// would see that in the number.
macro_rules! people_cte {
    () => {
        concat!(
            "given AS (
           SELECT g.user_id, g.group_id, g.level FROM chain c
             JOIN access_grants g ON g.workspace_id = $1 AND g.access_list_id = c.id
         ), named AS (
           SELECT user_id, level FROM given WHERE user_id IS NOT NULL
           UNION
           SELECT gm.user_id, given.level FROM given
             JOIN group_members gm ON gm.workspace_id = $1 AND gm.group_id = given.group_id
           UNION
           SELECT m.user_id, given.level FROM given
             JOIN memberships m ON m.workspace_id = $1 AND m.role <> 'guest'
            WHERE given.user_id IS NULL AND given.group_id IS NULL
         ), people AS (
           SELECT n.user_id, m.role = 'guest' AS is_guest,
                  LEAST(max(n.level), ",
            $crate::access::highest_level!("m.role"),
            ")::smallint AS level
             FROM named n
             JOIN memberships m ON m.workspace_id = $1 AND m.user_id = n.user_id
            GROUP BY n.user_id, m.role
         )"
        )
    };
}
pub(crate) use people_cte;

/// Counts whoever is on the list of `$place`, or on one that it adds to: see `people_cte`. `$lists` finds the lists that
/// decide what the caller may know of it, for `readable_cte!`. `$place` finds the `list` and the `space_id` of what the caller can read, or nothing.
/// `$is_public` says whether a public link shows it, as `, shown AS (…)`.
macro_rules! audience_of {
    ($lists:expr, $place:literal, $is_public:expr) => {
        concat!(
            readable_cte!(among $lists),
            ", place AS (",
            $place,
            "), ",
            chain_cte!("(SELECT list FROM place)"),
            ", ",
            people_cte!(),
            ", counted AS (
               SELECT count(*) AS readers, count(*) FILTER (WHERE is_guest) AS guests FROM people
             )",
            $is_public,
            "
             SELECT (SELECT s.name FROM spaces s
                       JOIN access_lists top ON top.workspace_id = $1 AND top.space_id = s.id
                                            AND top.page_id IS NULL
                       JOIN readable r ON r.id = top.id
                      WHERE s.workspace_id = $1 AND s.id = place.space_id),
                    counted.readers, counted.guests, shown.is_public
               FROM place CROSS JOIN counted CROSS JOIN shown"
        )
    };
}

/// The name of the space, everybody, the guests among them, and whether anybody else can read it.
type Counted = (Option<String>, i64, i64, bool);

fn audience(found: Option<Counted>, hidden: Refusal) -> Result<Audience, DbError> {
    let (space, readers, guests, is_public) = found.ok_or(hidden)?;
    let number = |count: i64| u32::try_from(count).map_err(|error| DbError::Internal(error.into()));
    Ok(Audience {
        space: space.map(decode).transpose()?,
        readers: number(readers)?,
        guests: number(guests)?,
        is_public,
    })
}

impl Db {
    /// How many people can read a page.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if there is no such page or the caller cannot see it. Otherwise fails if the
    /// query fails.
    pub async fn page_audience(&self, scope: &Scope, page: PageId) -> Result<Audience, DbError> {
        let sql = audience_of!(
            lists_around!("$5"),
            "SELECT p.access_list_id AS list, p.space_id FROM pages p
               JOIN readable r ON r.id = p.access_list_id
              WHERE p.workspace_id = $1 AND p.id = $5",
            concat!(
                ", ",
                shows_page_cte!("$5"),
                ", shown AS (SELECT EXISTS (SELECT 1 FROM public) AS is_public)"
            )
        );
        let found = audience(self.counted(sql, scope, page.0).await?, Refusal::NO_PAGE)?;
        Ok(Audience {
            is_public: found.is_public && scope.public_links() == PublicLinksSwitch::On,
            ..found
        })
    }

    /// How many people can read the pages of a space that have no access list of their own.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] if there is no such space or the caller cannot open it. Otherwise fails if
    /// the query fails.
    pub async fn space_audience(&self, scope: &Scope, space: SpaceId) -> Result<Audience, DbError> {
        let sql = audience_of!(
            "SELECT id FROM access_lists WHERE workspace_id = $1 AND space_id = $5 AND page_id IS NULL",
            "SELECT l.id AS list, l.space_id FROM access_lists l JOIN readable r ON r.id = l.id
              WHERE l.workspace_id = $1 AND l.space_id = $5 AND l.page_id IS NULL",
            ", shown AS (SELECT FALSE AS is_public)"
        );
        audience(self.counted(sql, scope, space.0).await?, Refusal::NO_SPACE)
    }

    async fn counted(
        &self,
        sql: &'static str,
        scope: &Scope,
        id: Uuid,
    ) -> Result<Option<Counted>, DbError> {
        let found = as_reader(sql, scope).bind(id).fetch_optional(&self.pool);
        Ok(found.await?)
    }
}
