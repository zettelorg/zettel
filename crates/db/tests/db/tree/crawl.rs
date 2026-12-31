//! How many calls it takes to read all pages for somebody who does no more than the tool for the tree says (`ABOUT` in
//! `crates/tools/src/tree.rs`): send all ids with something below them that is not shown, a hundred at a time, and go on
//! with a list that was cut.

use anyhow::{Result, ensure};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, Grantee, Limit, PageId, PageTree, PartOf, SpaceId, TreeDepth, TreeItem,
    TreeItemKind, WorkspaceId,
};
use zettel_db::{Db, PageIds, Scope, TreeFrom, WantedTree};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, TestSpace, Tree};

use super::outline::parents;
use crate::support::{scope, world};

/// What a reader knows who began with everything.
#[derive(Default)]
struct Reader {
    calls: usize,
    /// Every page that was shown and not asked for.
    found: Vec<PageId>,
    /// What goes alone: spaces, and lists that were cut.
    alone: Vec<TreeFrom>,
    /// Pages with something below them that is not shown.
    pages: Vec<PageId>,
}

impl Reader {
    fn next(&mut self) -> Result<Option<TreeFrom>> {
        if let Some(from) = self.alone.pop() {
            return Ok(Some(from));
        }
        if self.pages.is_empty() {
            return Ok(None);
        }
        let later = self.pages.split_off(self.pages.len().min(PageIds::MAX));
        let now = std::mem::replace(&mut self.pages, later);
        Ok(Some(TreeFrom::Pages(now.try_into()?)))
    }

    fn take(&mut self, items: &[TreeItem], from: &TreeFrom) {
        let parents = parents(items);
        for (at, item) in items.iter().enumerate() {
            let id = item.id().0;
            let is_named = matches!(from, TreeFrom::Pages(_)) && item.depth() == 0;
            if item.kind() != TreeItemKind::Space && !is_named {
                self.found.push(PageId(id));
            }
            if item.subpages().get() == 0 || parents.contains(&Some(at)) {
                continue;
            }
            match item.kind() {
                TreeItemKind::Space => self.alone.push(TreeFrom::Space(SpaceId(id))),
                TreeItemKind::Page | TreeItemKind::Database => self.pages.push(PageId(id)),
            }
        }
    }
}

/// Reads everything, and fails if that takes more than `most` calls. Without a depth, as somebody who says none.
async fn read_all(
    db: &Db,
    scope: &Scope,
    (depth, limit): (Option<TreeDepth>, Limit<PageTree>),
    most: usize,
) -> Result<Vec<PageId>> {
    let mut reader = Reader::default();
    reader.alone.push(TreeFrom::Everything);
    while let Some(from) = reader.next()? {
        reader.calls += 1;
        ensure!(reader.calls <= most, "more than {most} calls");
        let depth = depth.unwrap_or_else(|| from.usual_depth());
        let wanted = WantedTree { from, depth, limit };
        let part = db.page_tree(scope, &wanted).await?;
        reader.take(&part.items, &wanted.from);
        reader.alone.extend(part.next.map(TreeFrom::After));
    }
    reader.found.sort_by_key(|page| page.0);
    Ok(reader.found)
}

/// For each page the number of the one that it is in: 60 are at the top, about 800 are in one, and most of the others in one
/// of the first. The numbers are the same every time.
const PARENTS: &str = "SELECT CASE WHEN i < 60 THEN NULL WHEN random() < 1 / 6.0 THEN 50
                                  ELSE floor(i * power(random(), 2))::int END
                         FROM generate_series(0, $1 - 1) i ORDER BY i";

/// So many pages in these spaces.
async fn many(db: &TestDb, workspace: WorkspaceId, spaces: &[TestSpace], pages: i32) -> Result<()> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SELECT setseed(0.42)")
        .execute(&mut *tx)
        .await?;
    let parents: Vec<Option<i32>> = sqlx::query_scalar(PARENTS)
        .bind(pages)
        .fetch_all(&mut *tx)
        .await?;
    let mut made: Vec<(Uuid, Option<Uuid>, TestSpace)> = Vec::new();
    for (number, parent) in parents.into_iter().enumerate() {
        let (above, space) = match parent {
            None => (None, spaces[number % spaces.len()]),
            Some(parent) => {
                let (id, _, space) = made[usize::try_from(parent)?];
                (Some(id), space)
            }
        };
        made.push((PageId::generate().0, above, space));
    }
    let ids: Vec<Uuid> = made.iter().map(|(id, ..)| *id).collect();
    let above: Vec<Option<Uuid>> = made.iter().map(|(_, above, _)| *above).collect();
    let in_spaces: Vec<Uuid> = made.iter().map(|(.., space)| space.id.0).collect();
    let lists: Vec<Uuid> = made.iter().map(|(.., space)| space.list.0).collect();
    sqlx::query(
        "INSERT INTO pages (workspace_id, id, parent_id, space_id, access_list_id, position, title)
         SELECT $1, id, parent, space, list, 'd' || lpad(i::text, 6, '0'), 'Page ' || i
           FROM unnest($2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[]) WITH ORDINALITY AS p (id, parent, space, list, i)",
    )
    .bind(workspace.0)
    .bind(ids)
    .bind(above)
    .bind(in_spaces)
    .bind(lists)
    .execute(&mut *tx)
    .await?;
    Ok(tx.commit().await?)
}

#[tokio::test]
async fn whoever_does_as_the_tool_says_reads_everything_in_a_few_calls() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    PageWorld::create(&test_db, a).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let all = async || -> Result<Vec<PageId>> {
        let all = db
            .every_page(&member, PartOf::default())
            .await?
            .items
            .into_iter();
        Ok(all.map(|page| page.id).collect())
    };
    // However little there is in one answer, there is an end, and nothing comes twice.
    let least = (Some(TreeDepth::MIN), Limit::ONE);
    assert_eq!(read_all(&db, &member, least, 20).await?, all().await?);

    let fixtures = Tree::new(&test_db, a);
    let mut spaces = Vec::new();
    for number in 1..=8 {
        let space = fixtures.team_space(&format!("Space {number}")).await?;
        let everyone = Grantee::Everyone;
        fixtures
            .grant(space.list, everyone, AccessLevel::Edit)
            .await?;
        spaces.push(space);
    }
    many(&test_db, a.id, &spaces, 4_980).await?;
    let all = all().await?;
    assert!(all.len() > 4_980, "one part has them all: {}", all.len());
    // With 500 in each, 10 calls are the fewest there can be, and 17 with 300.
    for (asked, most) in [
        ((Some(TreeDepth::MAX), Limit::MOST), 15),
        ((None, Limit::USUAL), 22),
    ] {
        assert_eq!(read_all(&db, &member, asked, most).await?, all, "{asked:?}");
    }
    test_db.close().await
}
