//! Some levels of the tree, for whoever reads it from top to bottom. What they cost follows what is shown: see
//! `rows.rs`.
//!
//! What is directly below an item is there as a whole or not at all, and the shortest lists come first. So whoever asks
//! again for each item that has pages below it, and none here, gets no page a second time, and gets further with every
//! answer: the shortest list that is asked for always fits, or it is longer than any answer. Then it is cut, and only
//! then, and [`PageTree::next`] says where it goes on.
//!
//! All of it is read in one transaction, as it was at one moment. So a page that somebody moves meanwhile is there once, and
//! a list has as many pages as were counted.

mod grown;
mod lists;
mod rows;

use std::collections::HashSet;

use zettel_api::{
    ApiErrorCode, Limit, PageId, PageTree, SpaceId, TreeCursor, TreeDepth, TreePlace,
};

use self::grown::{Grown, NextLevel};
use self::lists::List;
use self::rows::{In, Look};
pub(super) use self::rows::{count, most_counted, pages_below};
use super::PageIds;
use crate::{Db, DbError, Refusal, Scope};

impl Refusal {
    /// For a list to go on with that is not there, or not any more, and for one that the caller cannot open: they must
    /// not be told apart.
    pub const NO_SUCH_LIST: Self = Self::new(
        ApiErrorCode::BadRequest,
        "`after` is in a list that is not here, or not any more: ask from the beginning",
    )
    .in_field("after");
}

/// What the tree is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeFrom {
    /// Every space, and what is in none that the caller can open.
    Everything,
    Space(SpaceId),
    /// Each of these pages by itself. One that the caller cannot open, or that is in the trash, is left out.
    Pages(PageIds),
    /// The rest of a list that was cut.
    After(TreeCursor),
}

impl TreeFrom {
    /// How deep it goes for somebody who does not say. A list that only everything has goes on as it began.
    #[must_use]
    pub fn usual_depth(&self) -> TreeDepth {
        match self {
            Self::Everything => TreeDepth::OF_EVERYTHING,
            Self::Space(_) | Self::Pages(_) => TreeDepth::OF_A_PLACE,
            Self::After(cursor) => match cursor.place() {
                TreePlace::Space(_) | TreePlace::Detached { space_id: None, .. } => {
                    TreeDepth::OF_EVERYTHING
                }
                TreePlace::Top { .. }
                | TreePlace::Below { .. }
                | TreePlace::Detached {
                    space_id: Some(_), ..
                } => TreeDepth::OF_A_PLACE,
            },
        }
    }
}

/// Which part of the tree somebody wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedTree {
    pub from: TreeFrom,
    pub depth: TreeDepth,
    /// The most items beside the space or the pages that are asked for.
    pub limit: Limit<PageTree>,
}

impl Db {
    /// Some levels of the tree as the caller sees it: the spaces, or a space or some pages with what is in them. The levels
    /// are filled one after the other, and in each the shortest lists first, until there is no room for another whole list.
    /// Pages in something that the caller cannot open are on the first level behind everything else; whoever asks
    /// about pages is not told of them. The rows of a database are counted, and there only if it is one of those pages.
    /// What is in the trash is left out.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] if the caller cannot open the space, and [`Refusal::NO_SUCH_LIST`] for a place in a list that
    /// is not there. Otherwise fails if a query fails.
    pub async fn page_tree(&self, scope: &Scope, wanted: &WantedTree) -> Result<PageTree, DbError> {
        let mut tx = self.one_moment().await?;
        let mut look = Look::new(scope, &mut tx);
        let mut grown = Grown::new(wanted.limit);
        let next = look
            .first_level(&mut grown, &wanted.from, wanted.limit)
            .await?;
        while let Some(level) = grown.next_level(wanted.depth) {
            let NextLevel {
                in_spaces,
                in_pages,
            } = level;
            let of_spaces = look.lines_in(In::Spaces, &in_spaces.parents, None).await?;
            let of_pages = look.lines_in(In::Pages, &in_pages.parents, None).await?;
            grown.add(&in_spaces, of_spaces);
            grown.add(&in_pages, of_pages);
        }
        tx.commit().await?;
        let items = grown.in_reading_order();
        Ok(PageTree { items, next })
    }
}

impl Look<'_> {
    /// Puts what is asked for into `grown`, and the list that has to be there before anything below it. Answers with where
    /// that goes on if it is too long.
    async fn first_level(
        &mut self,
        grown: &mut Grown,
        from: &TreeFrom,
        limit: Limit<PageTree>,
    ) -> Result<Option<TreeCursor>, DbError> {
        let (above, lists) = match from {
            TreeFrom::Everything => (None, List::of_everything()),
            TreeFrom::Space(space) => {
                let item = self.space(*space).await?.ok_or(Refusal::NO_SPACE)?;
                (Some(grown.show(item.clone())), List::of_space(*space, item))
            }
            TreeFrom::Pages(ids) => {
                let mut known = HashSet::new();
                let ids: Vec<PageId> = ids.as_slice().to_vec();
                let ids = ids.into_iter().filter(|id| known.insert(*id)).collect();
                for item in self.pages(ids).await? {
                    grown.show(item);
                }
                let Some((at, item)) = grown.too_long() else {
                    grown.look_below_all();
                    return Ok(None);
                };
                (Some(at), List::of_page(item))
            }
            TreeFrom::After(cursor) => (None, self.behind(cursor.place()).await?),
        };
        // One more than there is room for tells whether there is more.
        let most = limit.get() + 1;
        let mut found = Vec::new();
        for list in lists {
            if found.len() < usize::from(most) {
                found.extend(self.listed(list, most).await?);
            }
        }
        Ok(grown.start_with(found, above))
    }
}
