//! Favourites and recent pages: what a member keeps for themselves.

use std::time::Duration;

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, Favorite, PageId, PageOrder, Position, RecentPage};

use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tenancy::read_all;
use crate::tree::position::{PositionError, between, sequence};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceSignal};

/// After this time, a visit counts half.
const HALF_LIFE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How many visited pages are kept for one member of a workspace.
const KEPT_VISITS: i64 = 1000;

/// How many of them are sent.
const SENT_VISITS: i64 = 200;

/// A score as it is now, of a row that was visited a while ago. `$half_life` is the parameter that holds
/// [`HALF_LIFE`] in seconds. The limit on how often it is halved is there because Postgres fails when
/// the result is too small for it.
macro_rules! score_now {
    ($half_life:literal) => {
        concat!(
            "v.score * power(0.5::float8, least(100,
               greatest(0, extract(epoch FROM now() - v.visited_at)) / ",
            $half_life,
            ")::float8)"
        )
    };
}

impl Refusal {
    /// For a favourite that should go next to a page which is none, or which the caller cannot see.
    pub const NO_SUCH_FAVORITE: Self = Self::new(
        ApiErrorCode::BadRequest,
        "`before` and `after` must name another favourite",
    );
}

#[derive(sqlx::FromRow)]
struct FavoriteRow {
    page_id: Uuid,
    position: String,
}

impl TryFrom<FavoriteRow> for Favorite {
    type Error = DbError;

    fn try_from(row: FavoriteRow) -> Result<Self, DbError> {
        Ok(Self {
            page_id: PageId(row.page_id),
            position: decode(row.position)?,
        })
    }
}

/// A favourite, and whether its owner gets to see it.
#[derive(sqlx::FromRow)]
struct StoredRow {
    #[sqlx(flatten)]
    favorite: FavoriteRow,
    is_shown: bool,
}

#[derive(sqlx::FromRow)]
struct VisitRow {
    page_id: Uuid,
    visited_at: OffsetDateTime,
    score_milli: i64,
}

impl TryFrom<VisitRow> for RecentPage {
    type Error = DbError;

    fn try_from(row: VisitRow) -> Result<Self, DbError> {
        Ok(Self {
            page_id: PageId(row.page_id),
            visited_at: row.visited_at.into(),
            score_milli: decode(row.score_milli)?,
        })
    }
}

/// Where a page goes among the favourites.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    At(Position),
    /// There is no room left at that place, so all of them get new positions, in this order.
    Renumbered(Vec<(PageId, Position)>),
}

/// Another favourite of the same member. One that is not shown keeps its place, for when it is again, but
/// nobody can name it.
#[derive(Debug, Clone)]
struct Other {
    page_id: PageId,
    position: Position,
    is_shown: bool,
}

/// Finds a place for `page` among `others`, which are all in order.
fn place(others: &[Other], page: PageId, order: PageOrder) -> Result<Place, DbError> {
    let find = |named: PageId| {
        let at = others
            .iter()
            .position(|other| other.is_shown && other.page_id == named);
        at.ok_or(Refusal::NO_SUCH_FAVORITE)
    };
    // How many come before it.
    let at = match order {
        PageOrder::First => 0,
        PageOrder::Last => others.len(),
        PageOrder::Before { page_id } => find(page_id)?,
        PageOrder::After { page_id } => find(page_id)? + 1,
    };
    let position = |at: Option<usize>| at.and_then(|at| others.get(at)).map(|o| &o.position);
    match between(position(at.checked_sub(1)), position(Some(at))) {
        Ok(position) => Ok(Place::At(position)),
        Err(PositionError::TooLong(_)) => {
            let mut pages: Vec<PageId> = others.iter().map(|other| other.page_id).collect();
            pages.insert(at, page);
            let positions = sequence(pages.len())?;
            Ok(Place::Renumbered(
                pages.into_iter().zip(positions).collect(),
            ))
        }
        Err(bug @ (PositionError::NotOrdered | PositionError::Malformed)) => Err(bug.into()),
    }
}

impl Db {
    /// The caller's favourites in their order, without those that are in the trash or that the caller
    /// cannot see now.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn favorites(&self, scope: &Scope) -> Result<Vec<Favorite>, DbError> {
        let rows: Vec<FavoriteRow> = as_reader(
            concat!(
                readable_cte!(),
                "SELECT f.page_id, f.position FROM page_favorites f
                   JOIN pages p ON p.workspace_id = $1 AND p.id = f.page_id
                   JOIN readable r ON r.id = p.access_list_id
                  WHERE f.workspace_id = $1 AND f.user_id = $2 AND p.trashed_at IS NULL
                  ORDER BY f.position, f.page_id"
            ),
            scope,
        )
        .fetch_all(&self.pool)
        .await?;
        read_all(rows)
    }

    /// Makes a page a favourite, or gives it another place among them.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] and [`Refusal::NO_SUCH_FAVORITE`]. Otherwise fails if a query fails.
    pub async fn set_favorite(
        &self,
        scope: &Scope,
        page: PageId,
        order: PageOrder,
    ) -> Result<(), DbError> {
        retry(|| self.set_favorite_once(scope, page, order)).await
    }

    async fn set_favorite_once(
        &self,
        scope: &Scope,
        page: PageId,
        order: PageOrder,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.reads_page(page).await?;
        let others = other_favorites(&mut tx, page).await?;
        let places = match place(&others, page, order)? {
            Place::At(position) => vec![(page, position)],
            Place::Renumbered(all) => all,
        };
        store(&mut tx, &places).await?;
        commit_favorites(tx).await
    }

    /// Takes a page out of the caller's favourites, if it is one.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`]. Otherwise fails if a query fails.
    pub async fn remove_favorite(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        retry(|| self.remove_favorite_once(scope, page)).await
    }

    async fn remove_favorite_once(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.reads_page(page).await?;
        let removed = sqlx::query(
            "DELETE FROM page_favorites WHERE workspace_id = $1 AND user_id = $2 AND page_id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(page.0)
        .execute(tx.conn())
        .await?;
        if removed.rows_affected() == 0 {
            return Ok(());
        }
        commit_favorites(tx).await
    }

    /// The pages that the caller opened last, the latest first, at most 200. Leaves out those that are in
    /// the trash or that the caller cannot see now.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn recent(&self, scope: &Scope) -> Result<Vec<RecentPage>, DbError> {
        let rows: Vec<VisitRow> = as_reader(
            concat!(
                readable_cte!(),
                "SELECT v.page_id, v.visited_at,
                        least(4294967295, 1000 * ",
                score_now!("$5"),
                ")::bigint AS score_milli
                   FROM page_visits v
                   JOIN pages p ON p.workspace_id = $1 AND p.id = v.page_id
                   JOIN readable r ON r.id = p.access_list_id
                  WHERE v.workspace_id = $1 AND v.user_id = $2 AND p.trashed_at IS NULL
                  ORDER BY v.visited_at DESC, v.page_id DESC LIMIT $6"
            ),
            scope,
        )
        .bind(HALF_LIFE.as_secs_f64())
        .bind(SENT_VISITS)
        .fetch_all(&self.pool)
        .await?;
        read_all(rows)
    }

    /// Remembers that the caller opened a page just now. Whoever opens it again within a minute has
    /// opened it once.
    ///
    /// Nobody but the caller sees this, so it takes no lock of the workspace and announces nothing. A
    /// page that is new here takes the place of the oldest one once there are 1,000. The rows that the
    /// statement begins with do not have the new one among them. An old one that somebody opens at the
    /// same moment has another time then, and stays.
    ///
    /// # Errors
    ///
    /// [`Refusal::TOKEN_TOO_WEAK`] and [`Refusal::NO_PAGE`]. Otherwise fails if the query fails.
    pub async fn record_visit(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        scope.may_write()?;
        retry(|| self.record_visit_once(scope, page)).await
    }

    async fn record_visit_once(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let visited: Option<(bool,)> = as_reader(
            concat!(
                readable_cte!(),
                ", visit AS (
                   INSERT INTO page_visits AS v (workspace_id, user_id, page_id, visited_at, score)
                   SELECT $1, $2, p.id, now(), 1 FROM pages p JOIN readable r ON r.id = p.access_list_id
                    WHERE p.workspace_id = $1 AND p.id = $5
                   ON CONFLICT (workspace_id, user_id, page_id) DO UPDATE
                     SET visited_at = greatest(v.visited_at, now()),
                         score = CASE WHEN v.visited_at > now() - interval '1 minute' THEN v.score
                                      ELSE ",
                score_now!("$6"),
                " + 1 END
                   RETURNING old.page_id IS NULL AS is_new
                 ), dropped AS (
                   DELETE FROM page_visits v
                    USING (SELECT o.page_id, o.visited_at FROM page_visits o
                            WHERE o.workspace_id = $1 AND o.user_id = $2
                            ORDER BY o.visited_at DESC, o.page_id DESC OFFSET $7 - 1) AS oldest
                    WHERE v.workspace_id = $1 AND v.user_id = $2 AND v.page_id = oldest.page_id
                      AND v.visited_at = oldest.visited_at AND (SELECT is_new FROM visit)
                 )
                 SELECT is_new FROM visit"
            ),
            scope,
        )
        .bind(page.0)
        .bind(HALF_LIFE.as_secs_f64())
        .bind(KEPT_VISITS)
        .fetch_optional(&self.pool)
        .await?;
        visited.map(drop).ok_or(Refusal::NO_PAGE.into())
    }
}

/// The caller's favourites but for `page`, in their order.
async fn other_favorites(tx: &mut WorkspaceTx, page: PageId) -> Result<Vec<Other>, DbError> {
    let stored = as_reader::<StoredRow>(
        concat!(
            readable_cte!(),
            "SELECT f.page_id, f.position, r.id IS NOT NULL AND p.trashed_at IS NULL AS is_shown
               FROM page_favorites f
               JOIN pages p ON p.workspace_id = $1 AND p.id = f.page_id
               LEFT JOIN readable r ON r.id = p.access_list_id
              WHERE f.workspace_id = $1 AND f.user_id = $2 AND f.page_id <> $5
              ORDER BY f.position, f.page_id"
        ),
        tx.scope(),
    );
    let rows = stored.bind(page.0).fetch_all(tx.conn()).await?;
    rows.into_iter()
        .map(|row| {
            let Favorite { page_id, position } = row.favorite.try_into()?;
            Ok(Other {
                page_id,
                position,
                is_shown: row.is_shown,
            })
        })
        .collect()
}

async fn store(tx: &mut WorkspaceTx, places: &[(PageId, Position)]) -> Result<(), DbError> {
    let (workspace, user) = (tx.scope().workspace_id(), tx.scope().user_id());
    let pages: Vec<Uuid> = places.iter().map(|(page, _)| page.0).collect();
    let positions: Vec<&str> = places.iter().map(|(_, at)| at.as_str()).collect();
    sqlx::query(
        "INSERT INTO page_favorites (workspace_id, user_id, page_id, position)
         SELECT $1, $2, new.page_id, new.position
           FROM unnest($3::uuid[], $4::text[]) AS new(page_id, position)
         ON CONFLICT (workspace_id, user_id, page_id) DO UPDATE SET position = EXCLUDED.position",
    )
    .bind(workspace.0)
    .bind(user.0)
    .bind(pages)
    .bind(positions)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Commits a change of the caller's favourites. Only they are told.
async fn commit_favorites(mut tx: WorkspaceTx) -> Result<(), DbError> {
    let user = tx.scope().user_id();
    tx.signal(WorkspaceSignal::FavoritesChanged(user));
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn others(positions: &[&str]) -> Vec<Other> {
        let other = |position: &&str| Other {
            page_id: PageId::generate(),
            position: Position::try_from((*position).to_owned()).unwrap(),
            is_shown: true,
        };
        positions.iter().map(other).collect()
    }

    #[test]
    fn a_page_goes_where_it_was_told_to() {
        let others = others(&["a0", "a1", "a2"]);
        let [first, second, third] = [0, 1, 2].map(|n: usize| others[n].page_id);
        let page = PageId::generate();
        for (order, low, high) in [
            (PageOrder::First, "", "a0"),
            (PageOrder::Last, "a2", "b"),
            (PageOrder::Before { page_id: first }, "", "a0"),
            (PageOrder::Before { page_id: third }, "a1", "a2"),
            (PageOrder::After { page_id: second }, "a1", "a2"),
            (PageOrder::After { page_id: third }, "a2", "b"),
        ] {
            let Ok(Place::At(at)) = place(&others, page, order) else {
                panic!("{order:?}");
            };
            assert!(low < at.as_str() && at.as_str() < high, "{order:?}: {at:?}");
        }
        assert!(matches!(
            place(&[], page, PageOrder::Last),
            Ok(Place::At(_))
        ));
    }

    #[test]
    fn only_another_favourite_that_is_shown_can_be_named() {
        let mut others = others(&["a0", "a1"]);
        others[1].is_shown = false;
        let page = PageId::generate();
        for named in [page, PageId::generate(), others[1].page_id] {
            for order in [
                PageOrder::Before { page_id: named },
                PageOrder::After { page_id: named },
            ] {
                let refused = place(&others, page, order);
                assert!(
                    matches!(refused, Err(DbError::Refused(Refusal::NO_SUCH_FAVORITE))),
                    "{refused:?}"
                );
            }
        }
    }

    #[test]
    fn without_room_all_get_new_positions_in_the_same_order() {
        let long = format!("a0{}1", "0".repeat(197));
        let others = others(&["Zz", "a0", &long, "a1"]);
        let page = PageId::generate();
        let after = PageOrder::After {
            page_id: others[1].page_id,
        };
        let Ok(Place::Renumbered(all)) = place(&others, page, after) else {
            panic!("there was room");
        };
        let pages: Vec<PageId> = all.iter().map(|(page, _)| *page).collect();
        let [a, b, c, d] = [0, 1, 2, 3].map(|n: usize| others[n].page_id);
        assert_eq!(pages, [a, b, page, c, d]);
        assert!(all.is_sorted_by(|(_, one), (_, next)| one < next));
    }
}
