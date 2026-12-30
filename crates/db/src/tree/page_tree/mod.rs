//! Some levels of the tree, for whoever reads it from top to bottom. What they cost follows what is shown: see
//! `rows.rs`.
//!
//! The levels are read one after the other, and between two of them somebody may move a page. So a page that comes
//! a second time is left out, and a page that is moved from a level still to come to one that was read is missing, as
//! it would be from a list that was asked for just before.

mod grown;
mod rows;

use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, PageId, PageTree, Placement, SpaceId, TreeDepth, TreeItem,
    TreeItemId, TreeLimit,
};

use self::grown::{Grown, NextLevel};
use self::rows::{Hold, In, Parents};
use super::{PageAccess, PagePlace};
use crate::{Db, DbError, Refusal, Scope};

impl Refusal {
    /// For a place to go on at that is not in the list that is asked for, and for one that the caller cannot see: they
    /// must not be told apart.
    const NOT_IN_THIS_TREE: Self = Self::new(
        ApiErrorCode::BadRequest,
        "`after` is not in this list, or not any more: ask from the beginning",
    );
}

/// What the tree is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeStart {
    /// Every space, and what is in none that the caller can open.
    Everything,
    Space(SpaceId),
    Page(PageId),
}

impl TreeStart {
    /// The one thing that the list begins with, if it is about one.
    fn id(self) -> Option<TreeItemId> {
        match self {
            Self::Everything => None,
            Self::Space(space) => Some(space.into()),
            Self::Page(page) => Some(page.into()),
        }
    }
}

/// Which part of the tree somebody wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WantedTree {
    pub start: TreeStart,
    pub depth: TreeDepth,
    pub limit: TreeLimit,
    /// The `next` of the part before.
    pub after: Option<TreeItemId>,
}

/// Where a part goes on. The list that can be cut has two pieces: what is in the start, in its order, and then the
/// pages in something that the caller cannot open, by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GoesOn {
    Beginning,
    /// Behind this one of what is in the start.
    Behind(Uuid),
    /// Behind this one of the detached pages.
    BehindDetached(Uuid),
}

/// The two pieces of the list that can be cut.
#[derive(Debug, Default)]
struct List {
    /// The spaces, or what is directly in the start.
    held: Vec<TreeItem>,
    detached: Vec<TreeItem>,
}

/// Whether the reader of a page cannot open what it is in. A page at the top is in its space.
fn hold(page: &PageAccess) -> Hold {
    match (page.placement(), page.space_id()) {
        (Placement::Child { .. }, _) | (Placement::Root, Some(_)) => Hold::Attached,
        (Placement::Detached, _) | (Placement::Root, None) => Hold::Detached,
    }
}

/// Where the list goes on behind `page`, which the caller can read, if it is in the list.
fn behind(start: TreeStart, page: &PageAccess) -> Option<GoesOn> {
    let id = page.page_id().0;
    let is_in = match start {
        TreeStart::Everything => false,
        TreeStart::Space(space) => {
            page.placement() == Placement::Root && page.space_id() == Some(space)
        }
        TreeStart::Page(parent_id) => page.placement() == Placement::Child { parent_id },
    };
    let is_apart = hold(page) == Hold::Detached
        && match start {
            TreeStart::Everything => true,
            TreeStart::Space(space) => page.space_id() == Some(space),
            TreeStart::Page(_) => false,
        };
    match (is_in, is_apart) {
        (true, _) => Some(GoesOn::Behind(id)),
        (false, true) => Some(GoesOn::BehindDetached(id)),
        (false, false) => None,
    }
}

impl Db {
    /// Some levels of the tree as the caller sees it: the spaces, or a space or a page with what is in it. The levels
    /// are filled one after the other until there are as many as wanted. Pages in something that the caller cannot open
    /// are on the first level behind everything else; whoever asks about one page is not told of them. The rows of a
    /// database are left out, and what is in the trash.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] and [`Refusal::NO_PAGE`] if the caller cannot open what it is about,
    /// [`Refusal::PAGE_TRASHED`], and `bad_request` for an `after` that is not in the list. Otherwise fails if a query
    /// fails.
    pub async fn page_tree(&self, scope: &Scope, wanted: WantedTree) -> Result<PageTree, DbError> {
        let WantedTree {
            start,
            depth,
            limit,
            after,
        } = wanted;
        // What it is about is shown once, at the beginning.
        let shows_start = after.is_none() && start.id().is_some();
        let room = limit.get() - u16::from(shows_start);
        // One more than there is room for tells whether there is more.
        let list = async {
            let from = self.tree_goes_on(scope, start, after).await?;
            self.first_level(scope, start, from, room + 1).await
        };
        let (first, list) = tokio::join!(self.tree_start(scope, start), list);
        // Whether the caller may know of what it is about is said first, whatever else is wrong.
        let first = first?;
        let mut grown = Grown::new(first.filter(|_| shows_start), room);
        let next = grown.begin(list?);
        while let Some(level) = grown.next_level(depth) {
            let NextLevel {
                in_spaces,
                in_pages,
            } = level;
            let (of_spaces, of_pages) = tokio::try_join!(
                self.tree_lines_in(scope, (In::Spaces, &in_spaces.parents), None),
                self.tree_lines_in(scope, (In::Pages, &in_pages.parents), None),
            )?;
            grown.add(&in_spaces, of_spaces);
            grown.add(&in_pages, of_pages);
        }
        let items = grown.in_reading_order();
        Ok(PageTree { items, next })
    }

    /// The first item, if the list is about one thing.
    async fn tree_start(
        &self,
        scope: &Scope,
        start: TreeStart,
    ) -> Result<Option<TreeItem>, DbError> {
        match start {
            TreeStart::Everything => Ok(None),
            TreeStart::Space(space) => {
                let line = self.space_line(scope, space).await?;
                Ok(Some(line.ok_or(Refusal::NO_SPACE)?))
            }
            TreeStart::Page(page) => {
                let access = self.page_access(scope, page, AccessLevel::View).await?;
                match access.place() {
                    PagePlace::Live => {}
                    PagePlace::InTrash => return Err(Refusal::PAGE_TRASHED.into()),
                }
                let line = self.page_line(scope, page, hold(&access)).await?;
                Ok(Some(line.ok_or(Refusal::NO_PAGE)?))
            }
        }
    }

    async fn tree_goes_on(
        &self,
        scope: &Scope,
        start: TreeStart,
        after: Option<TreeItemId>,
    ) -> Result<GoesOn, DbError> {
        let Some(after) = after else {
            return Ok(GoesOn::Beginning);
        };
        // The part before had room for nothing but what the list is about.
        if start.id() == Some(after) {
            return Ok(GoesOn::Beginning);
        }
        let is_space = start == TreeStart::Everything
            && (self.space_line(scope, SpaceId(after.0)).await?).is_some();
        if is_space {
            return Ok(GoesOn::Behind(after.0));
        }
        let page = self.page_access(scope, PageId(after.0), AccessLevel::View);
        let page = match page.await {
            Err(DbError::Refused(Refusal::NO_PAGE)) => {
                return Err(Refusal::NOT_IN_THIS_TREE.into());
            }
            found => found?,
        };
        Ok(behind(start, &page).ok_or(Refusal::NOT_IN_THIS_TREE)?)
    }

    /// The list that is cut if it is too long, up to `most` of each of its pieces.
    async fn first_level(
        &self,
        scope: &Scope,
        start: TreeStart,
        from: GoesOn,
        most: u16,
    ) -> Result<List, DbError> {
        let behind = match from {
            GoesOn::Beginning => None,
            GoesOn::Behind(id) => Some(id),
            GoesOn::BehindDetached(id) => {
                let detached = self.detached_in(scope, start, Some(id), most).await?;
                return Ok(List {
                    held: Vec::new(),
                    detached,
                });
            }
        };
        let (held, detached) = tokio::try_join!(
            self.held_in(scope, start, behind, most),
            self.detached_in(scope, start, None, most),
        )?;
        Ok(List { held, detached })
    }

    /// The spaces, or what is directly in the start.
    async fn held_in(
        &self,
        scope: &Scope,
        start: TreeStart,
        after: Option<Uuid>,
        most: u16,
    ) -> Result<Vec<TreeItem>, DbError> {
        let (kind, parent) = match start {
            TreeStart::Everything => return self.space_lines(scope, after, most).await,
            TreeStart::Space(space) => (In::Spaces, space.0),
            TreeStart::Page(page) => (In::Pages, page.0),
        };
        let parent = Parents::one(parent, most);
        let lines = self.tree_lines_in(scope, (kind, &parent), after).await?;
        let lines = lines.into_iter().map(|(_, line)| line.in_the_start());
        Ok(lines.collect())
    }

    /// The pages in something that the caller cannot open, as far as they belong to the start.
    async fn detached_in(
        &self,
        scope: &Scope,
        start: TreeStart,
        after: Option<Uuid>,
        most: u16,
    ) -> Result<Vec<TreeItem>, DbError> {
        let space = match start {
            TreeStart::Everything => None,
            TreeStart::Space(space) => Some(space),
            TreeStart::Page(_) => return Ok(Vec::new()),
        };
        self.detached_lines(scope, space, after, most).await
    }
}
