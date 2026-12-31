//! What the levels of the tree have to be, made of the list of all pages: another query, and none of the code that
//! goes down level by level.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, Limit, ListLimit, PageId, PageNode, PageSpot, PageTitle, PageTree, PartOf,
    Placement, Space, TreeDepth, TreeItem, TreeItemId, TreeItemKind, TreeThing,
};
use zettel_db::{Db, PageIds, Scope, TreeFrom, WantedTree};

use crate::support::refused_as;

/// What the caller can open, by what it is in.
pub(super) struct Outline {
    spaces: Vec<Space>,
    pages: Vec<PageNode>,
}

/// An item, and by its id and its depth its place in the whole. A page can be there twice, below two of the pages that are
/// asked for, but never as deep.
type Places = BTreeMap<(TreeItemId, u8), usize>;

impl Outline {
    /// Everything there is, from the list of all pages.
    pub(super) async fn read(db: &Db, reader: &Scope) -> Result<Self> {
        let all = db.every_page(reader, PartOf::default()).await?;
        ensure!(all.next.is_none(), "there are more pages than one part has");
        Ok(Self {
            spaces: db.spaces(reader).await?,
            pages: all.items,
        })
    }

    /// The pages directly in something, in their order.
    fn below(&self, above: TreeItemId) -> Vec<&PageNode> {
        let is_in = |page: &&PageNode| match spot(page, 0) {
            PageSpot::Top { space_id, .. } => TreeItemId::from(space_id) == above,
            PageSpot::Below { parent_page_id, .. } => TreeItemId::from(parent_page_id) == above,
            PageSpot::Detached { .. } => false,
        };
        let mut found: Vec<_> = self.pages.iter().filter(is_in).collect();
        found.sort_by_key(|page| page.sort_key.as_ref().map(|at| at.as_str().to_owned()));
        found
    }

    /// The pages in something hidden, by id.
    fn detached(&self, from: &TreeFrom) -> Vec<&PageNode> {
        let is_in = |page: &&PageNode| {
            matches!(spot(page, 0), PageSpot::Detached { .. })
                && match from {
                    TreeFrom::Everything => true,
                    TreeFrom::Space(space) => page.in_space_id == Some(*space),
                    TreeFrom::Pages(_) | TreeFrom::After(_) => false,
                }
        };
        self.pages.iter().filter(is_in).collect()
    }

    fn item(&self, page: &PageNode, depth: u8) -> Result<TreeItem> {
        let thing = TreeThing::Page {
            id: page.id,
            kind: page.kind,
            spot: spot(page, depth),
        };
        let subpages = u16::try_from(self.below(page.id.into()).len())?.try_into()?;
        let (title, icon) = (page.title.clone(), page.icon.clone());
        Ok(TreeItem::new(thing, title, icon, subpages))
    }

    fn space(&self, space: &Space) -> Result<TreeItem> {
        let subpages = u16::try_from(self.below(space.id.into()).len())?.try_into()?;
        let title = PageTitle::nearest(space.name.as_str());
        let thing = TreeThing::Space(space.id);
        Ok(TreeItem::new(thing, title, space.icon.clone(), subpages))
    }

    /// Adds an item with everything below it, down to `deepest`. The rows of a database are left out if nobody `asked` for
    /// that one.
    fn grow(
        &self,
        item: TreeItem,
        asked: bool,
        deepest: u8,
        all: &mut Vec<TreeItem>,
    ) -> Result<()> {
        let (id, depth) = (item.id(), item.depth() + 1);
        let is_open = asked || item.kind() != TreeItemKind::Database;
        all.push(item);
        if depth <= deepest && is_open {
            for page in self.below(id) {
                self.grow(self.item(page, depth)?, false, deepest, all)?;
            }
        }
        Ok(())
    }

    /// The whole tree, if there were no limit. `None` for a space that the caller cannot open.
    fn whole(&self, from: &TreeFrom, depth: TreeDepth) -> Result<Option<Vec<TreeItem>>> {
        let (mut all, deepest) = (Vec::new(), depth.get());
        match from {
            TreeFrom::Everything => {
                for space in &self.spaces {
                    self.grow(self.space(space)?, true, deepest, &mut all)?;
                }
            }
            TreeFrom::Space(id) => {
                let Some(space) = self.spaces.iter().find(|space| space.id == *id) else {
                    return Ok(None);
                };
                self.grow(self.space(space)?, true, deepest, &mut all)?;
            }
            TreeFrom::Pages(ids) => {
                for id in once_each(ids) {
                    if let Some(page) = self.pages.iter().find(|page| page.id == id) {
                        self.grow(self.item(page, 0)?, true, deepest, &mut all)?;
                    }
                }
            }
            TreeFrom::After(_) => anyhow::bail!("a part is compared with its beginning"),
        }
        for page in self.detached(from) {
            self.grow(self.item(page, 0)?, false, deepest, &mut all)?;
        }
        Ok(Some(all))
    }

    /// The list that is cut if anything is: of several pages, that of the first one that has anything below it.
    fn list(&self, from: &TreeFrom) -> Vec<TreeItemId> {
        let detached = self.detached(from).into_iter().map(|page| page.id.into());
        let ids = |pages: Vec<&PageNode>| pages.into_iter().map(|page| page.id.into()).collect();
        let held: Vec<TreeItemId> = match from {
            TreeFrom::Everything => self.spaces.iter().map(|space| space.id.into()).collect(),
            TreeFrom::Space(space) => ids(self.below((*space).into())),
            TreeFrom::Pages(pages) => {
                let is_here = |id: &PageId| self.pages.iter().any(|page| page.id == *id);
                let here = once_each(pages).into_iter().filter(is_here);
                let mut lists = here.map(|id| self.below(id.into()));
                ids(lists.find(|list| !list.is_empty()).unwrap_or_default())
            }
            TreeFrom::After(_) => Vec::new(),
        };
        held.into_iter().chain(detached).collect()
    }

    /// Asks for the tree with as much as an answer can have, and with `limit`, and goes on with the list that is cut.
    pub(super) async fn compare(
        &self,
        (db, reader): (&Db, &Scope),
        from: &TreeFrom,
        (depth, limit): (u8, u16),
    ) -> Result<()> {
        let depth = TreeDepth::try_from(depth)?;
        let Some(whole) = self.whole(from, depth)? else {
            let refused = refused_as(db.page_tree(reader, &usual(from.clone())).await);
            ensure!(refused == Some(ApiErrorCode::NotFound), "{refused:?}");
            return Ok(());
        };
        let whole = Whole::new(whole);
        for limit in [Limit::MOST, Limit::read(Some(ListLimit::try_from(limit)?))?] {
            let mut wanted = WantedTree {
                from: from.clone(),
                depth,
                limit,
            };
            let mut part = db.page_tree(reader, &wanted).await?;
            whole.check(&part, &wanted)?;
            if part.next.is_none() {
                continue;
            }
            let found = part.items.iter().filter(|item| !is_asked(item, from));
            let mut listed: Vec<_> = found.map(TreeItem::id).collect();
            while let Some(next) = part.next.take() {
                wanted.from = TreeFrom::After(next);
                part = db.page_tree(reader, &wanted).await?;
                whole.check(&part, &wanted)?;
                let above = parents(&part.items);
                let first = part.items.iter().zip(above).filter(|(_, it)| it.is_none());
                listed.extend(first.map(|(item, _)| item.id()));
                ensure!(listed.len() <= whole.items.len(), "there is no end");
            }
            let list = self.list(from);
            ensure!(listed == list, "the parts have {listed:?} and not {list:?}");
        }
        Ok(())
    }
}

/// The tree with the depth and the limit of somebody who says nothing about them.
pub(super) fn usual(from: TreeFrom) -> WantedTree {
    WantedTree {
        from,
        depth: TreeDepth::default(),
        limit: Limit::USUAL,
    }
}

fn once_each(ids: &PageIds) -> Vec<PageId> {
    let mut known = BTreeSet::new();
    let ids = ids.as_slice().iter().copied();
    ids.filter(|id| known.insert(id.0)).collect()
}

fn spot(page: &PageNode, depth: u8) -> PageSpot {
    let space_id = page.in_space_id;
    match (page.placement(), space_id) {
        (Placement::Root, Some(space_id)) => PageSpot::Top { space_id, depth },
        (Placement::Child { parent_id }, _) => PageSpot::Below {
            parent_page_id: parent_id,
            space_id,
            depth,
        },
        (Placement::Root, None) | (Placement::Detached, _) => PageSpot::Detached { space_id },
    }
}

/// Whether an item is one that was asked for by its id.
fn is_asked(item: &TreeItem, from: &TreeFrom) -> bool {
    item.depth() == 0
        && match from {
            TreeFrom::Everything | TreeFrom::After(_) => false,
            TreeFrom::Space(space) => item.id() == (*space).into(),
            TreeFrom::Pages(ids) => ids.as_slice().iter().any(|id| item.id() == (*id).into()),
        }
}

/// What each item is directly below, if that is among them.
pub(super) fn parents(items: &[TreeItem]) -> Vec<Option<usize>> {
    let mut open: Vec<usize> = Vec::new();
    let parents = items.iter().enumerate().map(|(at, item)| {
        open.retain(|above| items[*above].depth() < item.depth());
        let parent = open.last().copied();
        open.push(at);
        parent
    });
    parents.collect()
}

/// All there is, if there were no limit.
struct Whole {
    items: Vec<TreeItem>,
    places: Places,
}

impl Whole {
    fn new(items: Vec<TreeItem>) -> Self {
        let places = items.iter().enumerate();
        let places = places.map(|(at, item)| ((item.id(), item.depth()), at));
        Self {
            places: places.collect(),
            items,
        }
    }

    /// Holds a part to the whole: what it has is as it is there and in that order, each list is there as a whole or not at
    /// all, and nothing is left out that there is room for. So a part that has room left is the whole.
    fn check(&self, part: &PageTree, wanted: &WantedTree) -> Result<()> {
        let mut found = Vec::new();
        for item in &part.items {
            let at = self.places.get(&(item.id(), item.depth()));
            let at = *at.with_context(|| format!("{item:?} is not in the whole"))?;
            ensure!(self.items[at] == *item, "{item:?} is {:?}", self.items[at]);
            found.push(at);
        }
        ensure!(found.is_sorted_by(|a, b| a < b), "out of order: {part:?}");

        let asked = |items: &[TreeItem]| {
            let asked = items.iter().filter(|item| is_asked(item, &wanted.from));
            asked.count()
        };
        let named = asked(&part.items);
        ensure!(named == asked(&self.items), "not all are there: {part:?}");
        let limit = usize::from(wanted.limit.get());
        let room = limit.checked_sub(part.items.len() - named);
        let room = room.with_context(|| format!("too many: {part:?}"))?;
        ensure!(
            part.next.is_none() || room == 0,
            "it ends too early: {part:?}"
        );

        let mut shown = vec![0; part.items.len()];
        for parent in parents(&part.items).into_iter().flatten() {
            shown[parent] += 1;
        }
        let mut cut = 0;
        for (item, shown) in part.items.iter().zip(shown) {
            let subpages = usize::from(item.subpages().get());
            let is_open = item.kind() != TreeItemKind::Database || is_asked(item, &wanted.from);
            let is_wanted = is_open && item.depth() < wanted.depth.get();
            ensure!(is_wanted || shown == 0, "{item:?} is open in {part:?}");
            cut += usize::from(shown > 0 && shown < subpages);
            ensure!(
                shown > 0 || !is_wanted || subpages == 0 || subpages > room,
                "there is room below {item:?} in {part:?}"
            );
        }
        let most = usize::from(part.next.is_some());
        ensure!(cut <= most, "{cut} lists are cut in {part:?}");
        Ok(())
    }
}
