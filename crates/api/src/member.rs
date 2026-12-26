//! The people in a workspace, and their groups.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{DisplayName, EmailAddress, GroupId, GroupName, Timestamp, UserId, WorkspaceRole};

/// A name to show next to something. Never an email address.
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UpdateMember {
    pub role: WorkspaceRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Group {
    pub id: GroupId,
    pub name: GroupName,
    pub member_ids: Vec<UserId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct GroupInput {
    pub name: GroupName,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Member::export_all(config)?;
    UpdateMember::export_all(config)?;
    Group::export_all(config)?;
    GroupInput::export_all(config)
}
