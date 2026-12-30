//! Whether many people may still have the pages open that they have open.
//!
//! One change of access can concern everybody in a workspace. To look up each connection by itself takes four
//! statements for each, so this answers for all of them with three.

use sqlx::FromRow;
use zettel_api::{AccessLevel, PageId, WorkspaceId};

use super::highest_level;
use crate::codec::decode;
use crate::tree::PagePlace;
use crate::{Db, DbError, Principal, Reach};

/// Somebody has a page open.
#[derive(Debug, Clone, Copy)]
pub struct Visit<'a> {
    pub caller: &'a Principal,
    pub page: PageId,
}

/// What became of a visit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The session or token has ended or expired, or the account is disabled.
    SignedOut,
    /// They are no member any more, or cannot read the page, or it is gone. Which of these is not told apart.
    NoPage,
    May {
        level: AccessLevel,
        place: PagePlace,
    },
}

/// By the same rules as `readable_cte!`, for many people and many pages: from each page's list up to the one that
/// stands alone. A test compares the two.
///
/// The grants are looked up for each visit by itself, and `OFFSET 0` keeps Postgres to that. To find the best of
/// everybody on every list first, and then join that, takes no more for a few visits. But Postgres cannot tell how many
/// lists a recursive query gives, and has compared all of them with everybody.
const STANDINGS: &str = concat!(
    "WITH RECURSIVE asked AS (
       SELECT * FROM unnest($2::uuid[], $3::uuid[], $4::smallint[], $5::uuid[])
                WITH ORDINALITY AS a (user_id, page_id, ceiling, space_id, number)
     ), wanted AS (
       SELECT p.id AS page_id, p.access_list_id AS list, p.trash_root_id IS NOT NULL AS is_trashed
         FROM pages p WHERE p.workspace_id = $1 AND p.id = ANY($3)
     ), chain AS (
       SELECT l.id AS list, l.id, l.inherits_from, l.page_id, l.space_id FROM access_lists l
        WHERE l.workspace_id = $1 AND l.id IN (SELECT list FROM wanted)
       UNION ALL
       SELECT c.list, l.id, l.inherits_from, l.page_id, l.space_id FROM chain c
         JOIN access_lists l ON l.workspace_id = $1 AND l.id = c.inherits_from
     ), member AS (
       SELECT m.user_id, m.role FROM memberships m
        WHERE m.workspace_id = $1 AND m.user_id = ANY($2)
     ), default_list AS (
       SELECT list, space_id, list = id AS is_own FROM chain WHERE page_id IS NULL
     )
     SELECT a.number, w.is_trashed,
            LEAST(best.level, a.ceiling, ",
    highest_level!("m.role"),
    ", CASE WHEN a.space_id IS NULL OR d.is_own THEN 40 ELSE 10 END)::smallint AS level
       FROM asked a
       JOIN member m ON m.user_id = a.user_id
       JOIN wanted w ON w.page_id = a.page_id
      CROSS JOIN LATERAL (
        SELECT max(given.level) AS level FROM (
          SELECT g.level FROM chain c
            JOIN access_grants g ON g.workspace_id = $1 AND g.access_list_id = c.id
           WHERE c.list = w.list
             AND CASE WHEN g.user_id IS NOT NULL THEN g.user_id = a.user_id
                      WHEN g.group_id IS NOT NULL THEN EXISTS (
                        SELECT 1 FROM group_members gm
                         WHERE gm.workspace_id = $1 AND gm.group_id = g.group_id AND gm.user_id = a.user_id)
                      ELSE m.role <> 'guest' END OFFSET 0
        ) given
      ) best
       LEFT JOIN default_list d ON d.list = w.list AND d.space_id = a.space_id
      WHERE best.level IS NOT NULL AND (a.space_id IS NULL OR d.space_id IS NOT NULL)"
);

#[derive(FromRow)]
struct StandingRow {
    /// Which of the visits, counted from 1.
    number: i64,
    is_trashed: bool,
    level: i16,
}

impl Db {
    /// Looks up the credentials, the memberships and the pages of all these visits, in their order.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn standings(
        &self,
        workspace: WorkspaceId,
        visits: &[Visit<'_>],
    ) -> Result<Vec<Standing>, DbError> {
        let callers: Vec<_> = visits.iter().map(|visit| visit.caller).collect();
        let callers = self.revalidate_all(workspace, &callers).await?;
        let mut standings = vec![Standing::SignedOut; visits.len()];
        // Of those whose credential is valid, which visit each one is.
        let mut asked = Vec::new();
        let (mut people, mut pages) = (Vec::new(), Vec::new());
        let (mut ceilings, mut spaces) = (Vec::new(), Vec::new());
        for (index, (visit, caller)) in visits.iter().zip(callers).enumerate() {
            let Some(caller) = caller else { continue };
            standings[index] = Standing::NoPage;
            let space = match caller.reach() {
                Reach::Workspace => None,
                Reach::Space(space) => Some(space.0),
                // `revalidate` knows nobody who shows its credential, so it does not come this far.
                Reach::OpenToAssistant => continue,
            };
            asked.push(index);
            people.push(caller.user_id().0);
            pages.push(visit.page.0);
            ceilings.push(caller.authority().ceiling().as_i16());
            spaces.push(space);
        }
        let rows: Vec<StandingRow> = sqlx::query_as(STANDINGS)
            .bind(workspace.0)
            .bind(people)
            .bind(pages)
            .bind(ceilings)
            .bind(spaces)
            .fetch_all(&self.pool)
            .await?;
        for row in rows {
            let number: usize = decode(row.number - 1)?;
            standings[asked[number]] = Standing::May {
                level: decode(row.level)?,
                place: if row.is_trashed {
                    PagePlace::InTrash
                } else {
                    PagePlace::Live
                },
            };
        }
        Ok(standings)
    }
}
