//! The people in a workspace, and their groups.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::{DisplayName, EmailAddress, GroupId, GroupName, Timestamp, UserId, WorkspaceRole};

/// A name to show next to something. Never an email address. Whoever has deleted their account is called `Deleted person`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Person {
    pub user_id: UserId,
    pub display_name: DisplayName,
}

/// Whether a member can sign in at all. An admin of the server decides that, not the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum MemberAccount {
    Enabled,
    /// An owner like this does not count as one: see `PATCH` of a member.
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Member {
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub email: EmailAddress,
    pub role: WorkspaceRole,
    pub joined_at: Timestamp,
    /// For admins and owners. `null` for everybody else, who can do nothing about it and need not
    /// know.
    pub account: Option<MemberAccount>,
}

wire_list! {
    /// The members of a workspace, by name.
    MemberList of Member, whole
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UpdateMember {
    pub role: WorkspaceRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Group {
    pub id: GroupId,
    pub name: GroupName,
    pub member_ids: Vec<UserId>,
    pub filling: GroupFilling,
}

wire_list! {
    /// The groups of a workspace, by name.
    GroupList of Group, whole
}

/// Who decides who is in a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum GroupFilling {
    /// The admins of the workspace.
    People,
    /// The sign-in provider, by a rule in the settings of the server or one that an admin of the server set in the
    /// browser. Nobody can rename or delete the group, nor put somebody in. An admin can take somebody out, who comes
    /// back if they are still in the group of the provider: at their next sign-in there, or within minutes if the
    /// server asks it again.
    Provider {
        /// Those whom somebody had put in before. No rule takes them out. A rule has put in all others.
        by_hand_ids: Vec<UserId>,
    },
}

/// What is to come for somebody who is not in a group any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AfterGroup {
    /// They stay out until somebody puts them in.
    StaysOut,
    /// The sign-in provider fills the group. If they are still in its group there, they come back when they next
    /// sign in through it, or within minutes if the server asks it again.
    MayComeBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RemovedFromGroup {
    pub afterwards: AfterGroup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct GroupInput {
    pub name: GroupName,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    MemberList::export_all(config)?;
    UpdateMember::export_all(config)?;
    GroupList::export_all(config)?;
    RemovedFromGroup::export_all(config)?;
    GroupInput::export_all(config)
}
