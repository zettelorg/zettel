//! Favourites and recent pages. Tests move rows into the past instead of waiting.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, Grantee, Limit, ListLimit, PageId, PageOrder, PartOf, RecentPage, RecentPageList,
    TokenScope, WorkspaceId,
};
use zettel_db::{Authority, Committed, Db, Refusal, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, TestSpace, Tree, World};

use crate::support::{eventually, refusal, scope, token_scope, world};

/// A member with a few pages in a space of their own.
struct Desk {
    test_db: TestDb,
    world: World,
    db: Db,
    member: Scope,
    space: TestSpace,
}

impl Desk {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let member = scope(&db, &world.a.member, world.a.id).await?;
        let space = Tree::new(&test_db, &world.a)
            .private_space(&world.a.member)
            .await?;
        Ok(Self {
            test_db,
            world,
            db,
            member,
            space,
        })
    }

    fn tree(&self) -> Tree<'_> {
        Tree::new(&self.test_db, &self.world.a)
    }

    async fn pages<const N: usize>(&self) -> Result<[PageId; N]> {
        let mut pages = Vec::new();
        for n in 0..N {
            pages.push(
                self.tree()
                    .page(self.space.top(), &format!("Page {n}"))
                    .await?,
            );
        }
        pages.try_into().ok().context("a wrong count")
    }

    async fn favorites(&self) -> Result<Vec<PageId>> {
        let list = self.db.favorites(&self.member).await?;
        assert!(
            list.is_sorted_by(|a, b| a.position < b.position),
            "{list:?}"
        );
        Ok(list.into_iter().map(|favorite| favorite.page_id).collect())
    }

    async fn recent(&self) -> Result<Vec<RecentPage>> {
        let first = self.db.recent(&self.member, PartOf::default()).await?;
        Ok(first.items)
    }

    async fn recent_pages(&self) -> Result<Vec<PageId>> {
        let list = self.recent().await?;
        Ok(list.into_iter().map(|visit| visit.page_id).collect())
    }

    /// Visits so many other pages, a minute apart, the last one a minute ago.
    async fn fill(&self, count: usize) -> Result<()> {
        let sql = "WITH made AS (
                     INSERT INTO pages (workspace_id, id, space_id, position, access_list_id)
                     SELECT $1::uuid, gen_random_uuid(), $2::uuid, 'b' || lpad(n::text, 4, '0') || '1',
                            $3::uuid
                       FROM generate_series(1, $5::int) n
                     RETURNING id, position
                   )
                   INSERT INTO page_visits (workspace_id, user_id, page_id, visited_at)
                   SELECT $1::uuid, $4::uuid, id,
                          now() - interval '1 minute' * substr(position, 2, 4)::int FROM made";
        let ids = [
            self.world.a.id.0,
            self.space.id.0,
            self.space.list.0,
            self.member.user_id().0,
        ];
        let [workspace, space, list, user] = ids.map(|id| id.to_string());
        let values = [&*workspace, &space, &list, &user, &count.to_string()];
        assert_eq!(self.test_db.run(sql, &values).await?, u64::try_from(count)?);
        Ok(())
    }

    /// Moves every visit of `page` back by `ago`, an interval as Postgres reads it.
    async fn back_date(&self, page: PageId, ago: &str) -> Result<()> {
        let sql = "UPDATE page_visits SET visited_at = visited_at - $2::interval
                    WHERE page_id = $1::uuid";
        let moved = self.test_db.run(sql, &[&page.0.to_string(), ago]).await?;
        assert_eq!(moved, 1);
        Ok(())
    }

    /// The visit of `page`, as it is in the list.
    async fn visit(&self, page: PageId) -> Result<RecentPage> {
        let list = self.recent().await?;
        let visit = list.into_iter().find(|visit| visit.page_id == page);
        visit.context("the page was not visited")
    }

    async fn close(self) -> Result<()> {
        self.test_db.close().await
    }
}

fn before(page_id: PageId) -> PageOrder {
    PageOrder::Before { page_id }
}

fn after(page_id: PageId) -> PageOrder {
    PageOrder::After { page_id }
}

#[tokio::test]
async fn favourites_keep_the_order_they_are_given() -> Result<()> {
    let desk = Desk::new().await?;
    let [a, b, c, d] = desk.pages().await?;
    for (page, order, expected) in [
        (a, PageOrder::Last, vec![a]),
        (b, PageOrder::Last, vec![a, b]),
        (c, PageOrder::First, vec![c, a, b]),
        (d, before(b), vec![c, a, d, b]),
        // Moving one that is there already.
        (c, after(a), vec![a, c, d, b]),
        (b, PageOrder::First, vec![b, a, c, d]),
        (b, PageOrder::First, vec![b, a, c, d]),
    ] {
        desk.db.set_favorite(&desk.member, page, order).await?;
        assert_eq!(desk.favorites().await?, expected, "{order:?}");
    }
    for expected in [vec![b, c, d], vec![b, c, d]] {
        desk.db.remove_favorite(&desk.member, a).await?;
        assert_eq!(desk.favorites().await?, expected);
    }
    desk.close().await
}

#[tokio::test]
async fn a_place_next_to_no_other_favourite_is_refused() -> Result<()> {
    let desk = Desk::new().await?;
    let [a, b, hidden] = desk.pages().await?;
    for page in [a, hidden] {
        desk.db
            .set_favorite(&desk.member, page, PageOrder::Last)
            .await?;
    }
    desk.tree().restrict(hidden).await?;
    for named in [a, hidden, PageId::generate()] {
        for order in [before(named), after(named)] {
            let refused = desk.db.set_favorite(&desk.member, a, order).await;
            assert_eq!(refusal(refused)?, Refusal::NO_SUCH_FAVORITE);
        }
    }
    let refused = desk.db.set_favorite(&desk.member, a, before(b)).await;
    assert_eq!(refusal(refused)?, Refusal::NO_SUCH_FAVORITE);
    assert_eq!(desk.favorites().await?, [a]);
    desk.close().await
}

/// Many moves to the same place use up the room there.
#[tokio::test]
async fn favourites_without_room_between_them_are_all_moved() -> Result<()> {
    let desk = Desk::new().await?;
    let [a, b, hidden, c] = desk.pages().await?;
    for page in [a, b, hidden] {
        desk.db
            .set_favorite(&desk.member, page, PageOrder::Last)
            .await?;
    }
    let list = desk.tree().restrict(hidden).await?;
    let narrow = "UPDATE page_favorites SET position = $2 WHERE page_id = $1::uuid";
    let long = format!("a0{}1", "0".repeat(197));
    for (page, position) in [(a, "a0"), (b, &long), (hidden, "a1")] {
        desk.test_db
            .run(narrow, &[&page.0.to_string(), position])
            .await?;
    }
    desk.db.set_favorite(&desk.member, c, after(a)).await?;
    assert_eq!(desk.favorites().await?, [a, c, b]);
    // The hidden one kept its place.
    let member = Grantee::User {
        user_id: desk.member.user_id(),
    };
    desk.tree().grant(list, member, AccessLevel::View).await?;
    assert_eq!(desk.favorites().await?, [a, c, b, hidden]);
    desk.close().await
}

#[tokio::test]
async fn only_what_can_be_seen_now_is_listed() -> Result<()> {
    let desk = Desk::new().await?;
    let [open, hidden, trashed] = desk.pages().await?;
    for page in [open, hidden, trashed] {
        desk.db
            .set_favorite(&desk.member, page, PageOrder::Last)
            .await?;
        desk.db.record_visit(&desk.member, page).await?;
    }
    let list = desk.tree().restrict(hidden).await?;
    desk.tree().trash(trashed).await?;
    assert_eq!(desk.favorites().await?, [open]);
    assert_eq!(desk.recent_pages().await?, [open]);

    // They come back with the access.
    let member = Grantee::User {
        user_id: desk.member.user_id(),
    };
    desk.tree().grant(list, member, AccessLevel::View).await?;
    assert_eq!(desk.favorites().await?, [open, hidden]);
    assert_eq!(desk.recent_pages().await?, [hidden, open]);
    desk.close().await
}

#[tokio::test]
async fn a_page_the_caller_cannot_see_is_like_one_that_does_not_exist() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    // Owns both workspaces, and may edit `b.root`.
    let both = scope(&db, &world.both, world.a.id).await?;
    for page in [a.restricted, a.diary, b.root, PageId::generate()] {
        let refused = [
            db.set_favorite(&both, page, PageOrder::Last).await,
            db.remove_favorite(&both, page).await,
            db.record_visit(&both, page).await,
        ];
        for refused in refused {
            assert_eq!(refusal(refused)?, Refusal::NO_PAGE);
        }
    }
    let kept =
        "SELECT user_id::text FROM page_favorites UNION SELECT user_id::text FROM page_visits";
    let kept = test_db.texts(kept, &[]).await?;
    assert!(!kept.contains(&Some(world.both.id.0.to_string())));

    let program = token_scope(&test_db, &db, &world.a, &world.a.member, TokenScope::Read).await?;
    let refused = [
        db.set_favorite(&program, a.root, PageOrder::Last).await,
        db.remove_favorite(&program, a.root).await,
        db.record_visit(&program, a.root).await,
    ];
    for refused in refused {
        let too_small = Authority::Token(TokenScope::Read).reaches(TokenScope::Write);
        assert_eq!(Err(refusal(refused)?), too_small);
    }
    test_db.close().await
}

#[tokio::test]
async fn everybody_has_their_own() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    db.set_favorite(&member, pages.root, PageOrder::Last)
        .await?;
    let told = |workspace: WorkspaceId, who: &Actor| Committed::Workspace {
        id: workspace,
        signals: vec![WorkspaceSignal::FavoritesChanged(who.id)],
    };
    assert_eq!(*signals.recv().await?, told(world.a.id, &world.a.member));

    // Taking out what is not in there changes nothing, and a visit is nobody else's business.
    db.remove_favorite(&owner, pages.root).await?;
    db.record_visit(&member, pages.root).await?;
    assert_eq!(db.favorites(&member).await?.len(), 1);
    assert!(db.favorites(&owner).await?.is_empty());
    let recent = db.recent(&owner, PartOf::default()).await?;
    assert_eq!((recent.items, recent.next), (Vec::new(), None));
    db.remove_favorite(&member, pages.root).await?;
    assert_eq!(*signals.recv().await?, told(world.a.id, &world.a.member));
    assert!(signals.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn a_visit_counts_half_after_30_days() -> Result<()> {
    let desk = Desk::new().await?;
    let [page] = desk.pages().await?;
    let near = |score: u32, expected: u32| score.abs_diff(expected) <= 1;
    desk.db.record_visit(&desk.member, page).await?;
    assert!(near(desk.visit(page).await?.score_milli, 1000));
    desk.back_date(page, "30 days").await?;
    assert!(near(desk.visit(page).await?.score_milli, 500));
    desk.db.record_visit(&desk.member, page).await?;
    assert!(near(desk.visit(page).await?.score_milli, 1500));
    desk.close().await
}

#[tokio::test]
async fn opening_a_page_twice_within_a_minute_counts_once() -> Result<()> {
    let desk = Desk::new().await?;
    let [page, other] = desk.pages().await?;
    desk.db.record_visit(&desk.member, page).await?;
    desk.db.record_visit(&desk.member, other).await?;
    desk.back_date(page, "50 seconds").await?;
    let first = desk.visit(page).await?;
    desk.db.record_visit(&desk.member, page).await?;
    let second = desk.visit(page).await?;
    assert!(second.visited_at > first.visited_at);
    assert!(second.score_milli <= 1000, "{second:?}");
    assert_eq!(desk.recent_pages().await?, [page, other]);
    desk.back_date(page, "70 seconds").await?;
    desk.db.record_visit(&desk.member, page).await?;
    assert!(desk.visit(page).await?.score_milli > 1990);
    desk.close().await
}

/// Two tabs open the same page, and others.
#[tokio::test]
async fn visits_at_the_same_moment_do_not_fail() -> Result<()> {
    let desk = Desk::new().await?;
    let pages: [PageId; 4] = desk.pages().await?;
    let mut visits = JoinSet::new();
    for n in 0..24 {
        let (db, member, page) = (desk.db.clone(), desk.member.clone(), pages[n % 4]);
        visits.spawn(async move { db.record_visit(&member, page).await });
    }
    while let Some(visit) = visits.join_next().await {
        visit??;
    }
    let list = desk.recent().await?;
    assert_eq!(list.len(), 4);
    assert!(
        list.iter().all(|visit| visit.score_milli <= 1000),
        "{list:?}"
    );
    desk.close().await
}

#[tokio::test]
async fn of_1001_visited_pages_the_oldest_is_forgotten() -> Result<()> {
    let desk = Desk::new().await?;
    let [oldest, second, new] = desk.pages().await?;
    for page in [oldest, second] {
        desk.db.record_visit(&desk.member, page).await?;
    }
    desk.back_date(oldest, "3 days").await?;
    desk.back_date(second, "2 days").await?;
    desk.fill(998).await?;
    let (page, me) = (oldest.0.to_string(), desk.member.user_id().0.to_string());
    let owner = scope(&desk.db, &desk.world.a.owner, desk.world.a.id).await?;
    let of_the_owner = "INSERT INTO page_visits (workspace_id, user_id, page_id, visited_at)
                        SELECT workspace_id, $1::uuid, id, now() - interval '9 days' FROM pages
                         WHERE id = $2::uuid";
    let owner = owner.user_id().0.to_string();
    let added = desk.test_db.run(of_the_owner, &[&owner, &page]).await?;
    assert_eq!(added, 1);
    let count = async || -> Result<Vec<Option<String>>> {
        let sql = "SELECT count(*)::text || ' ' || bool_or(page_id = $2::uuid)::text || ' '
                          || bool_or(page_id = $3::uuid)::text
                     FROM page_visits WHERE user_id = $1::uuid";
        let second = second.0.to_string();
        desk.test_db.texts(sql, &[&me, &page, &second]).await
    };
    assert_eq!(count().await?, [Some("1000 true true".to_owned())]);

    // One of them again: nothing has to go.
    desk.db.record_visit(&desk.member, second).await?;
    assert_eq!(count().await?, [Some("1000 true true".to_owned())]);
    desk.db.record_visit(&desk.member, new).await?;
    assert_eq!(count().await?, [Some("1000 false true".to_owned())]);

    let list = desk.recent().await?;
    assert_eq!(list.len(), 200);
    assert_eq!([list[0].page_id, list[1].page_id], [new, second]);
    assert!(list.is_sorted_by(|a, b| a.visited_at >= b.visited_at));
    let of_the_owner = "SELECT 1::text FROM page_visits WHERE user_id = $1::uuid";
    let left = desk.test_db.texts(of_the_owner, &[&owner]).await?;
    assert_eq!(left.len(), 1);
    desk.close().await
}

/// Each part begins where the one before it ended, also between pages that were opened at one moment. A page that is opened
/// meanwhile is at the beginning then, and the place that it had still leads to the rest.
#[tokio::test]
async fn recent_pages_come_in_parts() -> Result<()> {
    let desk = Desk::new().await?;
    let same: [PageId; 3] = desk.pages().await?;
    for page in same {
        desk.db.record_visit(&desk.member, page).await?;
    }
    desk.fill(4).await?;
    let at_once = "UPDATE page_visits SET visited_at = now() - interval '150 seconds'
                    WHERE page_id = ANY($1::uuid[])";
    let ids = format!("{{{}}}", same.map(|page| page.0.to_string()).join(","));
    assert_eq!(desk.test_db.run(at_once, &[&ids]).await?, 3);
    let whole = desk.recent_pages().await?;
    assert_eq!(whole.len(), 7);

    let in_parts = async |limit: Limit<RecentPageList>, opens: Option<PageId>| {
        let (mut found, mut after) = (Vec::new(), None);
        loop {
            let part = desk.db.recent(&desk.member, PartOf { after, limit });
            let part = part.await?;
            assert!(part.items.len() <= usize::from(limit.get()));
            found.extend(part.items.into_iter().map(|visit| visit.page_id));
            after = part.next;
            if after.is_none() {
                return anyhow::Ok(found);
            }
            if let Some(page) = opens.filter(|page| found.last() == Some(page)) {
                desk.db.record_visit(&desk.member, page).await?;
            }
        }
    };
    for size in [1, 2, 3, 7] {
        let limit = Limit::read(Some(ListLimit::try_from(size)?))?;
        assert_eq!(in_parts(limit, None).await?, whole, "{size}");
    }
    assert_eq!(in_parts(Limit::ONE, Some(whole[2])).await?, whole);
    assert_eq!(desk.recent_pages().await?[0], whole[2]);
    desk.close().await
}

/// The clock of the server went back, or another tab was a moment later.
#[tokio::test]
async fn the_time_of_a_visit_never_goes_back() -> Result<()> {
    let desk = Desk::new().await?;
    let [page] = desk.pages().await?;
    desk.db.record_visit(&desk.member, page).await?;
    desk.back_date(page, "-10 minutes").await?;
    let later = desk.visit(page).await?;
    desk.db.record_visit(&desk.member, page).await?;
    assert_eq!(desk.visit(page).await?.visited_at, later.visited_at);
    desk.close().await
}

/// Somebody opens the oldest page in one tab while another tab opens a new one, whose visit would take its
/// place.
#[tokio::test]
async fn the_oldest_page_stays_if_it_is_opened_at_that_moment() -> Result<()> {
    let desk = Desk::new().await?;
    let [oldest, new] = desk.pages().await?;
    desk.db.record_visit(&desk.member, oldest).await?;
    desk.back_date(oldest, "3 days").await?;
    desk.fill(999).await?;
    let mut tab = desk.test_db.pool().begin().await?;
    sqlx::query("UPDATE page_visits SET visited_at = now() WHERE page_id = $1")
        .bind(oldest.0)
        .execute(&mut *tab)
        .await?;
    let (db, member) = (desk.db.clone(), desk.member.clone());
    let mut visit = JoinSet::new();
    visit.spawn(async move { db.record_visit(&member, new).await });
    let waiting = "SELECT pid::text FROM pg_stat_activity
                    WHERE datname = current_database() AND wait_event_type = 'Lock'";
    eventually(async || Ok(!desk.test_db.texts(waiting, &[]).await?.is_empty())).await?;
    tab.commit().await?;
    visit.join_next().await.context("no visit")???;
    let recent = desk.recent_pages().await?;
    assert_eq!(recent[..2], [new, oldest]);
    desk.close().await
}

/// A score that nobody can reach, and one from so long ago that Postgres would call it an underflow.
#[tokio::test]
async fn a_score_always_fits_into_the_answer() -> Result<()> {
    let desk = Desk::new().await?;
    let [much, old] = desk.pages().await?;
    for page in [much, old] {
        desk.db.record_visit(&desk.member, page).await?;
    }
    let raise = "UPDATE page_visits SET score = 3e38 WHERE page_id = $1::uuid";
    desk.test_db.run(raise, &[&much.0.to_string()]).await?;
    desk.back_date(old, "200 years").await?;
    assert_eq!(desk.visit(much).await?.score_milli, u32::MAX);
    assert_eq!(desk.visit(old).await?.score_milli, 0);
    desk.db.record_visit(&desk.member, old).await?;
    assert_eq!(desk.visit(old).await?.score_milli, 1000);
    desk.close().await
}
