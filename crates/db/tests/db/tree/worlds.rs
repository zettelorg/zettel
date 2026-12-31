//! Everything that is read about pages, in random workspaces, against rules that were written down a
//! second time, in another way: `worlds/walk.sql` goes from page to page, and never looks at the list
//! that a page has stored.

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, InstanceRole, PageId, PageNode, PageState, PartOf, Placement, RestorePlace,
    SpaceId, WorkspaceId,
};
use zettel_db::{Db, PageIds, Scope, TreeFrom};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::outline::Outline;
use crate::support::{handle, refused_as, scope};

/// How many pairs of workspaces there are.
const WORLDS: i32 = 12;

/// A page, and what the walk says about it. Zero is no level at all.
#[derive(Debug, sqlx::FromRow)]
struct Walked {
    id: Uuid,
    space_id: Uuid,
    parent_id: Option<Uuid>,
    position: String,
    level: i32,
    level_above: i32,
    level_on_space: i32,
    is_live: bool,
    is_root: bool,
    can_go_back: bool,
    is_public: bool,
}

const WALK: &str = "SELECT p.id, p.space_id, p.parent_id, p.position,
        level_on_page($1, $2, p.id) AS level, level_on_page($1, $2, p.parent_id) AS level_above,
        level_on_space($1, $2, p.space_id) AS level_on_space, p.trashed_at IS NULL AS is_live,
        p.trash_root_id IS NOT DISTINCT FROM p.id AS is_root,
        p.trash_root_id IS NOT DISTINCT FROM p.id
          AND NOT EXISTS (SELECT 1 FROM pages a WHERE a.id = p.parent_id AND a.trashed_at IS NOT NULL)
          AS can_go_back,
        is_public_page(p.id) AS is_public
   FROM pages p WHERE p.workspace_id = ANY($3) ORDER BY p.id";

/// What of a page depends on its reader.
type Seen = (
    PageId,
    Option<SpaceId>,
    Placement,
    Option<String>,
    AccessLevel,
    bool,
);

fn seen(node: &PageNode) -> Seen {
    let position = node.sort_key.as_ref().map(|at| at.as_str().to_owned());
    (
        node.id,
        node.in_space_id,
        node.placement(),
        position,
        node.level,
        node.is_public,
    )
}

impl Walked {
    fn level(&self) -> Option<AccessLevel> {
        AccessLevel::ALL
            .into_iter()
            .find(|level| i32::from(level.as_i16()) == self.level)
    }

    fn expected(&self) -> Option<Seen> {
        let (space_is_seen, parent_is_seen) = (self.level_on_space > 0, self.level_above > 0);
        let (placement, place_is_seen) = match self.parent_id.map(PageId) {
            None => (Placement::Root, space_is_seen),
            Some(parent_id) if parent_is_seen => (Placement::Child { parent_id }, true),
            Some(_) => (Placement::Detached, false),
        };
        Some((
            PageId(self.id),
            space_is_seen.then_some(SpaceId(self.space_id)),
            placement,
            place_is_seen.then(|| self.position.clone()),
            self.level()?,
            self.is_public,
        ))
    }

    fn restore(&self) -> RestorePlace {
        match (self.level < 30, self.can_go_back) {
            (true, _) => RestorePlace::NotAllowed,
            (false, true) => RestorePlace::Original,
            (false, false) => RestorePlace::Choose,
        }
    }

    /// The trash has a line for it.
    fn is_listed(&self) -> bool {
        !self.is_live && self.level > 0 && (self.is_root || self.level_above == 0)
    }
}

/// How much was compared, so that a test that finds nothing to compare fails.
#[derive(Debug, Default)]
struct Tally {
    seen: usize,
    hidden: usize,
    detached: usize,
    in_hidden_spaces: usize,
    in_trash: usize,
    public: usize,
}

impl Tally {
    fn add(&mut self, page: &Walked) {
        let is_seen = page.level > 0;
        self.seen += usize::from(is_seen);
        self.hidden += usize::from(!is_seen);
        self.detached += usize::from(is_seen && page.parent_id.is_some() && page.level_above == 0);
        self.in_hidden_spaces += usize::from(is_seen && page.level_on_space == 0);
        self.in_trash += usize::from(page.is_listed());
        self.public += usize::from(is_seen && page.is_public);
    }
}

/// What the queries give `scope`, against `walked`: every page of both workspaces.
async fn compare(db: &Db, scope: &Scope, walked: &[Walked]) -> Result<()> {
    let live: Vec<Seen> = walked
        .iter()
        .filter(|page| page.is_live)
        .filter_map(Walked::expected)
        .collect();
    let tree = db.tree_page(scope, PartOf::default()).await?;
    assert_eq!(tree.items.iter().map(seen).collect::<Vec<_>>(), live);

    let ids: Vec<_> = walked.iter().map(|page| PageId(page.id)).collect();
    // The list finds the public pages from their links, and this one looks for a link from each page.
    let by_id = db.pages_by_id(scope, &PageIds::try_from(ids)?).await?;
    assert_eq!(by_id, tree.items);
    assert_eq!(
        db.every_page(scope, PartOf::default()).await?.items,
        tree.items
    );

    let mut trash: Vec<_> = walked
        .iter()
        .filter(|page| page.is_listed())
        .map(|page| (PageId(page.id), page.level(), page.restore()))
        .collect();
    let listed = db.trash(scope, PartOf::default()).await?.items;
    assert!(listed.is_sorted_by_key(|page| std::cmp::Reverse(page.at)));
    let mut listed: Vec<_> = listed
        .iter()
        .map(|page| (page.id, Some(page.level), page.restore))
        .collect();
    trash.sort_by_key(|page| page.0);
    listed.sort_by_key(|page| page.0);
    assert_eq!(listed, trash);

    // One query each, so not for all of them.
    for page in walked.iter().step_by(5) {
        let access = db.page_access(scope, PageId(page.id), AccessLevel::View);
        let access = match access.await {
            Ok(access) => access,
            refused => {
                let code = refused_as(refused).context("it failed")?;
                assert_eq!(
                    (page.expected(), code),
                    (None, zettel_api::ApiErrorCode::NotFound)
                );
                continue;
            }
        };
        let found = db.page(&access).await?;
        let (_, space, placement, _, level, _) = page.expected().context("it is hidden")?;
        assert_eq!(
            (access.space_id(), access.placement(), access.level()),
            (space, placement, level)
        );
        assert_eq!(found.state == PageState::Live, page.is_live);
        assert_eq!(Some(seen(&found.into())), page.expected());
    }
    Ok(())
}

/// The levels of the tree, against the list of all pages: from the beginning, from every tenth page and its space, and from all
/// of those pages at once, whether the reader can open them or not.
async fn compare_levels(db: &Db, scope: &Scope, walked: &[Walked]) -> Result<()> {
    let outline = Outline::read(db, scope).await?;
    let asks = (db, scope);
    let everything = TreeFrom::Everything;
    outline.compare(asks, &everything, (5, 7)).await?;
    let some = walked.iter().step_by(10);
    for (page, depth) in some.clone().zip((1..=5).cycle()) {
        let page_ids = PageIds::try_from(vec![PageId(page.id)])?;
        for (from, limit) in [
            (TreeFrom::Space(SpaceId(page.space_id)), 4),
            (TreeFrom::Pages(page_ids), 2),
        ] {
            let compared = outline.compare(asks, &from, (depth, limit));
            compared.await.with_context(|| format!("{from:?}"))?;
        }
    }
    let some: Vec<_> = some.map(|page| PageId(page.id)).collect();
    for ids in some.chunks(PageIds::MAX) {
        let from = TreeFrom::Pages(ids.to_vec().try_into()?);
        for limit in [1, 3, 10] {
            let compared = outline.compare(asks, &from, (2, limit));
            compared.await.with_context(|| format!("{from:?}"))?;
        }
    }
    Ok(())
}

/// The pages of `both` workspaces, for somebody in one of them.
async fn walk(pool: &PgPool, scope: &Scope, both: [Uuid; 2]) -> Result<Vec<Walked>> {
    let walked = sqlx::query_as(WALK)
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(both.to_vec());
    Ok(walked.fetch_all(pool).await?)
}

#[tokio::test]
async fn everybody_reads_what_a_walk_up_the_tree_gives_them() -> Result<()> {
    let test_db = TestDb::new().await?;
    let (pool, db) = (test_db.pool(), handle(&test_db));
    for sql in [
        include_str!("worlds/random.sql"),
        include_str!("worlds/walk.sql"),
    ] {
        sqlx::raw_sql(sql).execute(pool).await?;
    }
    let mut people = Vec::new();
    for index in 0..8 {
        people.push(Actor::create(pool, &format!("P{index}"), InstanceRole::User).await?);
    }
    let ids: Vec<Uuid> = people.iter().map(|person| person.id.0).collect();
    let mut tally = Tally::default();
    for world in 1..=WORLDS {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT setseed($1 / 100.0)")
            .bind(f64::from(world))
            .execute(&mut *tx)
            .await?;
        let mut both = [Uuid::nil(); 2];
        for workspace in &mut both {
            *workspace = sqlx::query_scalar("SELECT some_workspace($1)")
                .bind(&ids)
                .fetch_one(&mut *tx)
                .await?;
        }
        for workspace in both {
            sqlx::query("SELECT some_links($1)")
                .bind(workspace)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        for workspace in both {
            let mut readers = Vec::new();
            for person in &people {
                // Not everybody is in every workspace.
                readers.extend(scope(&db, person, WorkspaceId(workspace)).await.ok());
            }
            // A scope in hand is not what decides.
            sqlx::query("SELECT some_leave($1)")
                .bind(workspace)
                .execute(pool)
                .await?;
            for reader in readers {
                let walked = walk(pool, &reader, both).await?;
                walked.iter().for_each(|page| tally.add(page));
                compare(&db, &reader, &walked)
                    .await
                    .with_context(|| format!("world {world}, {reader:?}"))?;
                compare_levels(&db, &reader, &walked)
                    .await
                    .with_context(|| format!("levels in world {world}, {reader:?}"))?;
            }
        }
    }
    let Tally {
        seen,
        hidden,
        detached,
        in_hidden_spaces,
        in_trash,
        public,
    } = tally;
    assert!(
        seen > 800
            && hidden > 800
            && detached > 50
            && in_hidden_spaces > 50
            && in_trash > 50
            && public > 50,
        "{tally:?} proves little"
    );
    test_db.close().await
}
