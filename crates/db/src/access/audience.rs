//! How many people can read something.

use uuid::Uuid;
use zettel_api::{Audience, PageId, SpaceId};

use super::{as_reader, chain_cte, readable_cte};
use crate::codec::decode;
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

/// Counts whoever is on the list of `$place`, or on one that it adds to: see `people_cte`. `$place` finds the `list` and the `space_id` of what the caller can read, or nothing.
macro_rules! audience_of {
    ($place:literal) => {
        concat!(
            readable_cte!(),
            ", place AS (",
            $place,
            "), ",
            chain_cte!("(SELECT list FROM place)"),
            ", ",
            people_cte!(),
            ", counted AS (
               SELECT count(*) AS readers, count(*) FILTER (WHERE is_guest) AS guests FROM people
             )
             SELECT (SELECT s.name FROM spaces s
                       JOIN access_lists top ON top.workspace_id = $1 AND top.space_id = s.id
                                            AND top.page_id IS NULL
                       JOIN readable r ON r.id = top.id
                      WHERE s.workspace_id = $1 AND s.id = place.space_id),
                    counted.readers, counted.guests
               FROM place CROSS JOIN counted"
        )
    };
}

/// The name of the space, everybody, and the guests among them.
type Counted = (Option<String>, i64, i64);

fn audience(found: Option<Counted>, hidden: Refusal) -> Result<Audience, DbError> {
    let (space, readers, guests) = found.ok_or(hidden)?;
    let number = |count: i64| u32::try_from(count).map_err(|error| DbError::Internal(error.into()));
    Ok(Audience {
        space: space.map(decode).transpose()?,
        readers: number(readers)?,
        guests: number(guests)?,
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
            "SELECT p.access_list_id AS list, p.space_id FROM pages p
               JOIN readable r ON r.id = p.access_list_id
              WHERE p.workspace_id = $1 AND p.id = $5"
        );
        audience(self.counted(sql, scope, page.0).await?, Refusal::NO_PAGE)
    }

    /// How many people can read the pages of a space that have no access list of their own.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] if there is no such space or the caller cannot open it. Otherwise fails if
    /// the query fails.
    pub async fn space_audience(&self, scope: &Scope, space: SpaceId) -> Result<Audience, DbError> {
        let sql = audience_of!(
            "SELECT l.id AS list, l.space_id FROM access_lists l JOIN readable r ON r.id = l.id
              WHERE l.workspace_id = $1 AND l.space_id = $5 AND l.page_id IS NULL"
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
