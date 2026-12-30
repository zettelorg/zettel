//! What the levels of the tree have to be, made of the list of all pages: another query, and none of the code that
//! goes down level by level.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, PageId, PageKind, PageNode, PageTree, Placement, Space, TreeDepth, TreeItem,
    TreeItemId, TreeLimit,
};
use zettel_db::{Db, Scope, TreeStart, WantedTree};

use crate::support::refused_as;

/// What the caller can open, by what it is in.
pub(super) struct Outline {
    spaces: Vec<Space>,
    pages: Vec<PageNode>,
}

/// An item, and how far it is below the list that is cut if it is too long. That list itself is 0, and what it is
/// about has nothing.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    item: TreeItem,
    level: Option<u8>,
}

impl Outline {
    /// Everything there is, from the list of all pages.
    pub(super) async fn read(db: &Db, reader: &Scope) -> Result<Self> {
        let all = db.every_page(reader, None).await?;
        ensure!(all.next.is_none(), "there are more pages than one part has");
        Ok(Self {
            spaces: db.spaces(reader).await?,
            pages: all.pages,
        })
    }

    /// The pages directly in something, in their order. A row is in no list.
    fn below(&self, above: TreeItemId) -> Vec<&PageNode> {
        let is_database =
            |page: &PageNode| TreeItemId::from(page.id) == above && page.kind == PageKind::Database;
        if self.pages.iter().any(is_database) {
            return Vec::new();
        }
        let is_in = |page: &&PageNode| match (page.placement, page.space_id) {
            (Placement::Root, Some(space)) => TreeItemId::from(space) == above,
            (Placement::Child { parent_id }, _) => TreeItemId::from(parent_id) == above,
            (Placement::Root, None) | (Placement::Detached, _) => false,
        };
        let mut found: Vec<_> = self.pages.iter().filter(is_in).collect();
        found.sort_by_key(|page| page.position.as_ref().map(|at| at.as_str().to_owned()));
        found
    }

    /// The pages in something hidden, by id.
    fn detached(&self, start: TreeStart) -> Vec<&PageNode> {
        let is_in = |page: &&PageNode| {
            is_detached(page)
                && match start {
                    TreeStart::Everything => true,
                    TreeStart::Space(space) => page.space_id == Some(space),
                    TreeStart::Page(_) => false,
                }
        };
        self.pages.iter().filter(is_in).collect()
    }

    fn item(&self, page: &PageNode, depth: u8) -> Result<TreeItem> {
        let (id, title, icon) = (page.id, page.title.clone(), page.icon.clone());
        let subpages = u16::try_from(self.below(id.into()).len())?.try_into()?;
        let detached = is_detached(page);
        Ok(match page.kind {
            PageKind::Page => TreeItem::Page {
                id,
                title,
                icon,
                depth,
                subpages,
                detached,
            },
            PageKind::Database => TreeItem::Database {
                id,
                title,
                icon,
                depth,
                subpages,
                detached,
            },
        })
    }

    fn space(&self, space: &Space) -> Result<TreeItem> {
        Ok(TreeItem::Space {
            id: space.id,
            title: space.name.clone(),
            icon: space.icon.clone(),
            depth: 0,
            subpages: u16::try_from(self.below(space.id.into()).len())?.try_into()?,
        })
    }

    /// Adds an item with everything below it, down to `deepest`.
    fn grow(
        &self,
        item: TreeItem,
        level: Option<u8>,
        deepest: u8,
        lines: &mut Vec<Line>,
    ) -> Result<()> {
        let (id, depth) = (item.id(), item.depth() + 1);
        lines.push(Line { item, level });
        if depth <= deepest {
            let level = level.map_or(0, |level| level + 1);
            for page in self.below(id) {
                self.grow(self.item(page, depth)?, Some(level), deepest, lines)?;
            }
        }
        Ok(())
    }

    /// The whole list, if there were no limit. `None` for what the caller cannot open.
    fn whole(&self, start: TreeStart, depth: TreeDepth) -> Result<Option<Vec<Line>>> {
        let mut lines = Vec::new();
        let deepest = depth.get();
        match start {
            TreeStart::Everything => {
                for space in &self.spaces {
                    self.grow(self.space(space)?, Some(0), deepest, &mut lines)?;
                }
            }
            TreeStart::Space(id) => {
                let Some(space) = self.spaces.iter().find(|space| space.id == id) else {
                    return Ok(None);
                };
                self.grow(self.space(space)?, None, deepest, &mut lines)?;
            }
            TreeStart::Page(id) => {
                let Some(page) = self.pages.iter().find(|page| page.id == id) else {
                    return Ok(None);
                };
                self.grow(self.item(page, 0)?, None, deepest, &mut lines)?;
            }
        }
        for page in self.detached(start) {
            self.grow(self.item(page, 0)?, Some(0), deepest, &mut lines)?;
        }
        Ok(Some(lines))
    }

    /// Asks for the tree from `start`, all of it at once and in parts of `limit`.
    pub(super) async fn compare(
        &self,
        (db, reader): (&Db, &Scope),
        start: TreeStart,
        (depth, limit): (u8, u16),
    ) -> Result<()> {
        let depth = TreeDepth::try_from(depth)?;
        let ask = async |limit: TreeLimit, after| {
            let wanted = WantedTree {
                start,
                depth,
                limit,
                after,
            };
            db.page_tree(reader, wanted).await
        };
        let Some(whole) = self.whole(start, depth)? else {
            let refused = refused_as(ask(TreeLimit::MAX, None).await);
            ensure!(refused == Some(ApiErrorCode::NotFound), "{refused:?}");
            return Ok(());
        };
        let all = ask(TreeLimit::MAX, None).await?;
        let expected: Vec<_> = whole.iter().map(|line| line.item.clone()).collect();
        ensure!(all.items == expected, "it is {all:?} and not {expected:?}");
        ensure!(all.next.is_none(), "nothing is missing: {all:?}");

        let limit = TreeLimit::try_from(limit)?;
        let (mut listed, mut after) = (Vec::new(), None);
        loop {
            let part = ask(limit, after).await?;
            let is_first = after.is_none();
            listed.extend(check_part(&whole, &part, limit, is_first)?);
            ensure!(listed.len() <= whole.len(), "there is no end");
            let Some(next) = part.next else {
                break;
            };
            after = Some(next);
        }
        let list = whole.iter().filter(|line| line.level == Some(0));
        let list: Vec<_> = list.map(|line| line.item.id()).collect();
        ensure!(listed == list, "the parts have {listed:?} and not {list:?}");
        Ok(())
    }
}

fn is_detached(page: &PageNode) -> bool {
    match (page.placement, page.space_id) {
        (Placement::Detached, _) | (Placement::Root, None) => true,
        (Placement::Root, Some(_)) | (Placement::Child { .. }, _) => false,
    }
}

/// Holds a part to the whole: what it has is as it is there and in that order, and no level has anything while
/// something is missing on the one above. Answers with what it has of the list that is cut.
fn check_part(
    whole: &[Line],
    part: &PageTree,
    limit: TreeLimit,
    is_first: bool,
) -> Result<Vec<TreeItemId>> {
    let limit = usize::from(limit.get());
    ensure!(part.items.len() <= limit, "too many: {part:?}");
    let places: BTreeMap<_, _> = whole
        .iter()
        .enumerate()
        .map(|(at, it)| (it.item.id(), at))
        .collect();
    let mut found = Vec::new();
    for item in &part.items {
        let at = *places.get(&item.id()).context("it is not in the whole")?;
        ensure!(whole[at].item == *item, "{item:?} is {:?}", whole[at].item);
        found.push(at);
    }
    ensure!(found.is_sorted_by(|a, b| a < b), "out of order: {part:?}");
    let shows_start = found.iter().any(|at| whole[*at].level.is_none());
    let has_start = whole.iter().any(|line| line.level.is_none());
    ensure!(shows_start == (has_start && is_first), "{part:?}");
    ensure!(
        part.next.is_none() || part.items.len() == limit,
        "it ends too early: {part:?}"
    );
    let deepest = found.iter().filter_map(|at| whole[*at].level).max();
    if part.next.is_some() {
        ensure!(deepest.unwrap_or(0) == 0, "the list comes first: {part:?}");
    } else if is_first {
        let is_missing = |(at, line): &(usize, &Line)| !found.contains(at) && line.level < deepest;
        let missing = whole.iter().enumerate().find(is_missing);
        ensure!(
            missing.is_none(),
            "{missing:?} comes before what is in {part:?}"
        );
        let is_all = found.len() == whole.len();
        ensure!(is_all || found.len() == limit, "there is room: {part:?}");
    }
    let listed = found.iter().filter(|at| whole[**at].level == Some(0));
    Ok(listed.map(|at| whole[*at].item.id()).collect())
}

/// The tree of a page that its reader can open and that is in the trash.
pub(super) async fn is_in_trash(db: &Db, reader: &Scope, page: PageId) -> Result<()> {
    let wanted = WantedTree {
        start: TreeStart::Page(page),
        depth: TreeDepth::default(),
        limit: TreeLimit::default(),
        after: None,
    };
    let refused = refused_as(db.page_tree(reader, wanted).await);
    ensure!(refused == Some(ApiErrorCode::PageTrashed), "{refused:?}");
    Ok(())
}
