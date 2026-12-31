//! Spaces: the top level of a workspace. A page is always in one.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::words::words;
use crate::{
    AccessLevel, Icon, IconOrNone, ListEnd, Position, SpaceId, SpaceName, UserId, WrongField,
};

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
    /// Compared as text, it says the order of the team spaces. A private space is not in that order, and its key means
    /// nothing.
    pub sort_key: Position,
    /// What the reader may do with the pages that have no access list of their own.
    pub level: AccessLevel,
    pub assistant: SpaceAssistant,
}

wire_list! {
    /// The spaces that the reader can open.
    SpaceList of Space, whole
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
    /// An emoji. Left out, it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<Icon>,
    /// What everyone in the workspace but guests may do in it; each level includes the ones before it. Left out, only you and
    /// whom you let in can open it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub everyone: Option<AccessLevel>,
}

/// Where a team space goes among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceOrder {
    First,
    Last,
    Before { space_id: SpaceId },
    After { space_id: SpaceId },
}

/// Changes of a space: all that are there, or none if one of them cannot be made. Whatever is left out stays as it is.
/// Say at most one of `position`, `before_space_id` and `after_space_id`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangeSpace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<SpaceName>,
    /// `""` takes the icon away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<IconOrNone>,
    /// Puts it before all other team spaces, or after them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// The team space to put it directly before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_space_id: Option<SpaceId>,
    /// The team space to put it directly after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_space_id: Option<SpaceId>,
}

/// What is to change about a space. `None` leaves it as it is, so the default changes nothing. No request says that: see
/// [`ChangeSpace`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpaceEdit {
    pub name: Option<SpaceName>,
    pub icon: Option<IconOrNone>,
    pub order: Option<SpaceOrder>,
}

impl TryFrom<ChangeSpace> for SpaceEdit {
    type Error = WrongField;

    fn try_from(said: ChangeSpace) -> Result<Self, WrongField> {
        let ChangeSpace {
            name,
            icon,
            position,
            before_space_id,
            after_space_id,
        } = said;
        let order = match (position, before_space_id, after_space_id) {
            (None, None, None) => None,
            (Some(ListEnd::First), None, None) => Some(SpaceOrder::First),
            (Some(ListEnd::Last), None, None) => Some(SpaceOrder::Last),
            (None, Some(space_id), None) => Some(SpaceOrder::Before { space_id }),
            (None, None, Some(space_id)) => Some(SpaceOrder::After { space_id }),
            (_, Some(_), Some(_)) => {
                return Err(WrongField {
                    field: "after_space_id",
                    message: "say only one of `before_space_id` and `after_space_id`: each of them says the exact place",
                });
            }
            (Some(_), _, _) => {
                return Err(WrongField {
                    field: "position",
                    message: "leave out `position`: `before_space_id` and `after_space_id` say the exact place",
                });
            }
        };
        let edit = Self { name, icon, order };
        if edit == Self::default() {
            return Err(WrongField {
                field: "name",
                message: "say what to change, with `name`, `icon`, or one of `position`, `before_space_id` and \
                          `after_space_id`",
            });
        }
        Ok(edit)
    }
}

/// How a program of ours says it.
impl From<SpaceEdit> for ChangeSpace {
    fn from(edit: SpaceEdit) -> Self {
        let said = Self {
            name: edit.name,
            icon: edit.icon,
            ..Self::default()
        };
        match edit.order {
            None => said,
            Some(SpaceOrder::First) => Self {
                position: Some(ListEnd::First),
                ..said
            },
            Some(SpaceOrder::Last) => Self {
                position: Some(ListEnd::Last),
                ..said
            },
            Some(SpaceOrder::Before { space_id }) => Self {
                before_space_id: Some(space_id),
                ..said
            },
            Some(SpaceOrder::After { space_id }) => Self {
                after_space_id: Some(space_id),
                ..said
            },
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SpaceList::export_all(config)?;
    NewSpace::export_all(config)?;
    SpaceAssistantInput::export_all(config)?;
    ChangeSpace::export_all(config)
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
    fn several_things_change_at_once_and_what_is_not_named_stays() {
        let space_id = SpaceId::generate();
        let icon = |text: &str| IconOrNone::try_from(text.to_owned()).unwrap();
        let name = SpaceName::try_from("Kitchen".to_owned()).unwrap();
        let stays = SpaceEdit::default;
        for (body, edit) in [
            (
                json!({ "name": "Kitchen", "icon": "🌱", "position": "first" }),
                SpaceEdit {
                    name: Some(name),
                    icon: Some(icon("🌱")),
                    order: Some(SpaceOrder::First),
                },
            ),
            (
                json!({ "icon": "" }),
                SpaceEdit {
                    icon: Some(icon("")),
                    ..stays()
                },
            ),
            (
                json!({ "position": "last" }),
                SpaceEdit {
                    order: Some(SpaceOrder::Last),
                    ..stays()
                },
            ),
            (
                json!({ "before_space_id": space_id }),
                SpaceEdit {
                    order: Some(SpaceOrder::Before { space_id }),
                    ..stays()
                },
            ),
            (
                json!({ "after_space_id": space_id }),
                SpaceEdit {
                    order: Some(SpaceOrder::After { space_id }),
                    ..stays()
                },
            ),
        ] {
            let said: ChangeSpace = serde_json::from_value(body.clone()).unwrap();
            assert_eq!(SpaceEdit::try_from(said).unwrap(), edit, "{body}");
            assert_eq!(serde_json::to_value(ChangeSpace::from(edit)).unwrap(), body);
        }
    }

    #[test]
    fn a_change_that_says_nothing_or_two_places_is_refused() {
        let [one, other] = [(); 2].map(|()| SpaceId::generate());
        for (body, field) in [
            (json!({}), "name"),
            (json!({ "name": null, "icon": null }), "name"),
            (
                json!({ "position": "first", "before_space_id": one }),
                "position",
            ),
            (
                json!({ "position": "last", "after_space_id": one }),
                "position",
            ),
            (
                json!({ "before_space_id": one, "after_space_id": other }),
                "after_space_id",
            ),
            (
                json!({ "position": "last", "before_space_id": one, "after_space_id": other }),
                "after_space_id",
            ),
        ] {
            let said: ChangeSpace = serde_json::from_value(body.clone()).unwrap();
            let wrong = SpaceEdit::try_from(said).unwrap_err();
            assert_eq!(wrong.field, field, "{body}");
        }
        for not_one in [json!({ "name": " " }), json!({ "icon": "a" })] {
            assert!(serde_json::from_value::<ChangeSpace>(not_one).is_err());
        }
    }

    #[test]
    fn a_new_space_needs_only_a_name() {
        let new: NewSpace = serde_json::from_value(json!({ "name": "Kitchen" })).unwrap();
        assert_eq!((new.icon, new.everyone), (None, None));
    }
}
