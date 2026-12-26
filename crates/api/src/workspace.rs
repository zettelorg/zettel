//! Workspaces.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{WorkspaceId, WorkspaceName, WorkspaceSlug};

/// What a member may do in a workspace, from least to most. A role never opens a page: page access
/// is granted page by page and space by space.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceRole {
    /// Sees only what was shared with them: no spaces, no member list.
    Guest,
    Member,
    /// Manages members, groups, invites and spaces.
    Admin,
    /// An admin who can also delete the workspace and appoint owners.
    Owner,
}

words! {
    WorkspaceRole { Guest = "guest", Member = "member", Admin = "admin", Owner = "owner" }
}

/// A workspace, and the caller's role in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WorkspaceSummary {
    pub id: WorkspaceId,
    pub name: WorkspaceName,
    pub slug: WorkspaceSlug,
    pub role: WorkspaceRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewWorkspace {
    pub name: WorkspaceName,
    pub slug: WorkspaceSlug,
}

/// The address of a workspace never changes, so links to it stay valid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UpdateWorkspace {
    pub name: WorkspaceName,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    WorkspaceSummary::export_all(config)?;
    NewWorkspace::export_all(config)?;
    UpdateWorkspace::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_are_ordered_by_what_they_allow() {
        assert!(WorkspaceRole::Guest < WorkspaceRole::Member);
        assert!(WorkspaceRole::Member < WorkspaceRole::Admin);
        assert!(WorkspaceRole::Admin < WorkspaceRole::Owner);
    }
}
