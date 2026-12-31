//! Where a list of the tree goes on.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::newtypes::branded;
use crate::words::words;
use crate::{PageId, Position, SpaceId};

/// The two groups in which people see spaces: first those of the team.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceGroup {
    Team,
    Private,
}

words! {
    SpaceGroup { Team = "team", Private = "private" }
}

/// By what a space has its place among the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpacePlace {
    pub group: SpaceGroup,
    pub position: Position,
    /// The position of a private space means nothing, and two of them can have the same.
    pub id: SpaceId,
}

/// Behind what a list goes on. It holds the place itself and not only what was there, so what somebody moves between two
/// parts moves nothing else: the next part has all that is behind this place then. Only if so many went between two others
/// that the whole list got new positions, after some hundreds in one gap, can a page be left out or come twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreePlace {
    /// Among the spaces.
    Space(SpacePlace),
    /// Among the pages at the top of a space. No two of them have the same position.
    Top {
        space_id: SpaceId,
        position: Position,
    },
    /// Among the pages directly below a page, or the rows of a database.
    Below { page_id: PageId, position: Position },
    /// Among the pages in something that the reader cannot open, by id: all of them, or those in one space.
    Detached {
        space_id: Option<SpaceId>,
        id: PageId,
    },
}

/// Where a list of the tree goes on. Send back what `next` says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, format = "tree-cursor")]
#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
pub struct TreeCursor(TreePlace);

branded!(TreeCursor);

impl TreeCursor {
    #[must_use]
    pub fn place(&self) -> &TreePlace {
        &self.0
    }
}

impl From<TreePlace> for TreeCursor {
    fn from(place: TreePlace) -> Self {
        Self(place)
    }
}

/// Why text is no [`TreeCursor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a place in the tree must be the `next` of a part of it")]
pub struct TreeCursorError;

const TOP: &str = "top";
const BELOW: &str = "below";
const DETACHED: &str = "detached";

impl From<TreeCursor> for String {
    fn from(TreeCursor(place): TreeCursor) -> Self {
        match place {
            TreePlace::Space(SpacePlace {
                group,
                position,
                id,
            }) => format!("{}_{}_{}", group.as_str(), position.as_str(), id.0),
            TreePlace::Top { space_id, position } => {
                format!("{TOP}_{}_{}", space_id.0, position.as_str())
            }
            TreePlace::Below { page_id, position } => {
                format!("{BELOW}_{}_{}", page_id.0, position.as_str())
            }
            TreePlace::Detached { space_id: None, id } => format!("{DETACHED}_{}", id.0),
            TreePlace::Detached {
                space_id: Some(space),
                id,
            } => format!("{DETACHED}_{}_{}", space.0, id.0),
        }
    }
}

fn read(text: &str) -> Option<TreePlace> {
    let id = |text: &str| Uuid::try_parse(text).ok();
    let position = |text: &str| Position::try_from(text.to_owned()).ok();
    let parts: Vec<&str> = text.split('_').collect();
    Some(match parts.as_slice() {
        [TOP, space, at] => TreePlace::Top {
            space_id: SpaceId(id(space)?),
            position: position(at)?,
        },
        [BELOW, page, at] => TreePlace::Below {
            page_id: PageId(id(page)?),
            position: position(at)?,
        },
        [DETACHED, page] => TreePlace::Detached {
            space_id: None,
            id: PageId(id(page)?),
        },
        [DETACHED, space, page] => TreePlace::Detached {
            space_id: Some(SpaceId(id(space)?)),
            id: PageId(id(page)?),
        },
        [group, at, space] => TreePlace::Space(SpacePlace {
            group: SpaceGroup::try_from(*group).ok()?,
            position: position(at)?,
            id: SpaceId(id(space)?),
        }),
        _ => return None,
    })
}

impl TryFrom<String> for TreeCursor {
    type Error = TreeCursorError;

    fn try_from(text: String) -> Result<Self, TreeCursorError> {
        // One place is written in one way.
        read(&text)
            .map(Self)
            .filter(|cursor| String::from(cursor.clone()) == text)
            .ok_or(TreeCursorError)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_place_in_the_tree_is_read_as_it_is_written() {
        let one = "0190a0f5-7c1e-7b52-8a43-1f0e6b9d2c11";
        let two = "0190a0f5-7c1e-7b52-8a43-1f0e6b9d2c12";
        let (space, page) = (
            SpaceId(Uuid::try_parse(one).unwrap()),
            PageId(Uuid::try_parse(two).unwrap()),
        );
        let position = Position::try_from("a0V".to_owned()).unwrap();
        let among_spaces = |group| {
            TreePlace::Space(SpacePlace {
                group,
                position: position.clone(),
                id: space,
            })
        };
        let detached = |space_id| TreePlace::Detached { space_id, id: page };
        for (text, place) in [
            (format!("team_a0V_{one}"), among_spaces(SpaceGroup::Team)),
            (
                format!("private_a0V_{one}"),
                among_spaces(SpaceGroup::Private),
            ),
            (
                format!("top_{one}_a0V"),
                TreePlace::Top {
                    space_id: space,
                    position: position.clone(),
                },
            ),
            (
                format!("below_{two}_a0V"),
                TreePlace::Below {
                    page_id: page,
                    position: position.clone(),
                },
            ),
            (format!("detached_{two}"), detached(None)),
            (format!("detached_{one}_{two}"), detached(Some(space))),
        ] {
            let read: TreeCursor = serde_json::from_value(json!(text)).unwrap();
            assert_eq!(read.place(), &place);
            assert_eq!(serde_json::to_value(read).unwrap(), json!(text));
        }
        for bad in [
            "",
            one,
            "below",
            &format!("below_{one}"),
            &format!("below_{one}_a"),
            &format!("below_{one}_a0_"),
            &format!("below_{}_a0", one.to_uppercase()),
            &format!("Below_{one}_a0"),
            &format!("mine_a0_{one}"),
            &format!("detached_{one}_{two}_{two}"),
        ] {
            assert!(TreeCursor::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }
}
