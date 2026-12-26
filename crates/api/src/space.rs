//! Spaces: the top level of a workspace. A page is always in one.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{AccessLevel, Icon, Position, SpaceId, SpaceName, UserId};

/// Who a space is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpaceKind {
    /// Shared with whoever its access list names.
    Team,
    /// One member's own. It cannot be renamed, shared or deleted.
    Private {
        /// `null` once that member has left the workspace.
        owner: Option<UserId>,
    },
}

/// A space the reader can open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Space {
    pub id: SpaceId,
    pub kind: SpaceKind,
    pub name: SpaceName,
    pub icon: Option<Icon>,
    /// Among the team spaces. A private space is not in that order, and its position means nothing.
    pub position: Position,
    /// What the reader may do with the pages that have no access list of their own.
    pub level: AccessLevel,
}

/// A new team space. Whoever makes it has full access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewSpace {
    pub name: SpaceName,
    pub icon: Option<Icon>,
    /// What everyone in the workspace but guests may do in it; `null` for invited people only.
    pub everyone: Option<AccessLevel>,
}

/// Where a team space goes among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum SpaceOrder {
    First,
    Last,
    Before { space_id: SpaceId },
    After { space_id: SpaceId },
}

/// One change to a space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum SpaceEdit {
    Rename { name: SpaceName },
    SetIcon { icon: Icon },
    ClearIcon,
    Reorder { order: SpaceOrder },
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Space::export_all(config)?;
    NewSpace::export_all(config)?;
    SpaceEdit::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_private_space_names_its_owner_next_to_its_kind() {
        let owner = UserId::generate();
        for (kind, written) in [
            (SpaceKind::Team, json!({ "kind": "team" })),
            (
                SpaceKind::Private { owner: Some(owner) },
                json!({ "kind": "private", "owner": owner }),
            ),
            (
                SpaceKind::Private { owner: None },
                json!({ "kind": "private", "owner": null }),
            ),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), written);
            assert_eq!(serde_json::from_value::<SpaceKind>(written).unwrap(), kind);
        }
    }

    #[test]
    fn an_edit_says_what_it_changes() {
        let edit = json!({ "edit": "reorder", "order": { "to": "first" } });
        let read: SpaceEdit = serde_json::from_value(edit).unwrap();
        let first = SpaceOrder::First;
        assert_eq!(read, SpaceEdit::Reorder { order: first });
        let blank = json!({ "edit": "rename", "name": " " });
        assert!(serde_json::from_value::<SpaceEdit>(blank).is_err());
    }
}
