//! Spaces: the top level of a workspace. A page is always in one.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{AccessLevel, Icon, Position, SpaceId, SpaceName, UserId};

/// Who a space is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpaceKind {
    /// Shared with whoever its access list names.
    Team,
    /// One member's own. It cannot be renamed or shared, and not deleted while that member is in the
    /// workspace.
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
    pub assistant: SpaceAssistant,
}

/// Whether the assistant may read the pages of a space, where a workspace has one. It never reads for
/// somebody what they cannot open themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SpaceAssistant {
    /// A new team space is.
    Open,
    /// A private space is, until its owner opens it.
    Closed,
}

words! {
    SpaceAssistant { Open = "open", Closed = "closed" }
}

/// Opens or closes a space to the assistant, for everybody who can open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SpaceAssistantInput {
    pub assistant: SpaceAssistant,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum SpaceEdit {
    Rename { name: SpaceName },
    SetIcon { icon: Icon },
    ClearIcon,
    Reorder { order: SpaceOrder },
}

/// Written out, because of a value that is wrong a derived one cannot say in which field it is: it reads
/// the whole object before it knows which variant that is, and only then the fields.
impl<'de> Deserialize<'de> for SpaceEdit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Edit {
            Rename,
            SetIcon,
            ClearIcon,
            Reorder,
        }

        #[derive(Deserialize)]
        struct Fields {
            edit: Edit,
            name: Option<SpaceName>,
            icon: Option<Icon>,
            order: Option<SpaceOrder>,
        }

        let fields = Fields::deserialize(deserializer)?;
        let missing = D::Error::missing_field;
        Ok(match fields.edit {
            Edit::Rename => Self::Rename {
                name: fields.name.ok_or_else(|| missing("name"))?,
            },
            Edit::SetIcon => Self::SetIcon {
                icon: fields.icon.ok_or_else(|| missing("icon"))?,
            },
            Edit::ClearIcon => Self::ClearIcon,
            Edit::Reorder => Self::Reorder {
                order: fields.order.ok_or_else(|| missing("order"))?,
            },
        })
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Space::export_all(config)?;
    NewSpace::export_all(config)?;
    SpaceAssistantInput::export_all(config)?;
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

    /// Reading is written by hand, and writing is not.
    #[test]
    fn every_edit_is_read_as_it_is_written_and_needs_what_belongs_to_it() {
        let name = SpaceName::try_from("Kitchen".to_owned()).unwrap();
        let icon = Icon::try_from("🌱".to_owned()).unwrap();
        let order = SpaceOrder::Before {
            space_id: SpaceId::generate(),
        };
        for (edit, belongs) in [
            (SpaceEdit::Rename { name }, Some("name")),
            (SpaceEdit::SetIcon { icon }, Some("icon")),
            (SpaceEdit::ClearIcon, None),
            (SpaceEdit::Reorder { order }, Some("order")),
        ] {
            let mut written = serde_json::to_value(&edit).unwrap();
            let read: SpaceEdit = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(read, edit);
            let fields = written.as_object_mut().unwrap();
            assert_eq!(fields.len(), 1 + usize::from(belongs.is_some()));
            let Some(field) = belongs else {
                continue;
            };
            fields.remove(field).unwrap();
            let missing = serde_json::from_value::<SpaceEdit>(written).unwrap_err();
            assert_eq!(missing.to_string(), format!("missing field `{field}`"));
        }
        for not_an_edit in [json!({}), json!({ "edit": "delete" }), json!("clear_icon")] {
            assert!(serde_json::from_value::<SpaceEdit>(not_an_edit).is_err());
        }
    }
}
