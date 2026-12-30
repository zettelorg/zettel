//! The lists that can be cut, and where each of them goes on.

use zettel_api::{PageId, Position, SpaceId, SpacePlace, TreeItem, TreeItemKind, TreePlace};

use super::rows::{In, Look, Parents};
use crate::{DbError, Refusal};

/// A list of the tree, from its beginning or behind a place in it.
#[derive(Debug, Clone)]
pub(super) enum List {
    Spaces(Option<SpacePlace>),
    /// What is directly in a space or below a page, or the rows of a database.
    Inside {
        above: TreeItem,
        behind: Option<Position>,
    },
    /// The pages in something that the caller cannot open, all of them or those in one space.
    Detached {
        space_id: Option<SpaceId>,
        behind: Option<PageId>,
    },
}

/// An item of a list, with its place there: the list goes on behind that if it is cut after this item.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Listed {
    pub(super) item: TreeItem,
    pub(super) place: TreePlace,
}

impl List {
    pub(super) fn of_everything() -> Vec<Self> {
        vec![Self::Spaces(None), Self::detached(None)]
    }

    pub(super) fn of_space(id: SpaceId, space: TreeItem) -> Vec<Self> {
        vec![Self::inside(space, None), Self::detached(Some(id))]
    }

    pub(super) fn of_page(page: TreeItem) -> Vec<Self> {
        vec![Self::inside(page, None)]
    }

    fn inside(above: TreeItem, behind: Option<Position>) -> Self {
        Self::Inside { above, behind }
    }

    fn detached(space_id: Option<SpaceId>) -> Self {
        Self::Detached {
            space_id,
            behind: None,
        }
    }
}

/// The place of a page that is directly in `above`.
fn place_in(above: &TreeItem, position: Position) -> TreePlace {
    let id = above.id().0;
    match above.kind() {
        TreeItemKind::Space => TreePlace::Top {
            space_id: SpaceId(id),
            position,
        },
        TreeItemKind::Page | TreeItemKind::Database => TreePlace::Below {
            page_id: PageId(id),
            position,
        },
    }
}

impl Look<'_> {
    /// What is behind a place: the rest of its list, and what comes after that list.
    pub(super) async fn behind(&mut self, place: &TreePlace) -> Result<Vec<List>, DbError> {
        Ok(match place.clone() {
            TreePlace::Space(place) => vec![List::Spaces(Some(place)), List::detached(None)],
            TreePlace::Top { space_id, position } => {
                let space = self.space(space_id).await?.ok_or(Refusal::NO_SUCH_LIST)?;
                let rest = List::inside(space, Some(position));
                vec![rest, List::detached(Some(space_id))]
            }
            TreePlace::Below { page_id, position } => {
                let page = self.pages(vec![page_id]).await?.pop();
                let page = page.ok_or(Refusal::NO_SUCH_LIST)?;
                vec![List::inside(page, Some(position))]
            }
            TreePlace::Detached { space_id, id } => {
                // Which pages are in a space is not for somebody who cannot open it.
                if let Some(space) = space_id {
                    self.space(space).await?.ok_or(Refusal::NO_SUCH_LIST)?;
                }
                vec![List::Detached {
                    space_id,
                    behind: Some(id),
                }]
            }
        })
    }

    /// The first `most` of a list.
    pub(super) async fn listed(&mut self, list: List, most: u16) -> Result<Vec<Listed>, DbError> {
        match list {
            List::Spaces(behind) => self.spaces(behind, most).await,
            List::Inside { above, behind } => {
                let parent = Parents::one(above.id().0, most);
                let kind = In::from(above.kind());
                let lines = self.lines_in(kind, &parent, behind).await?.into_iter();
                let listed = lines.map(|line| Listed {
                    place: place_in(&above, line.position),
                    item: line.page.at(above.inside()),
                });
                Ok(listed.collect())
            }
            List::Detached { space_id, behind } => self.detached(space_id, behind, most).await,
        }
    }
}
