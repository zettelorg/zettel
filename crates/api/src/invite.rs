//! Invites: single-use links into a workspace.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::words::words;
use crate::{
    AccessLevel, CopyableLink, DisplayName, EmailAddress, InviteId, InviteLabel, InviteToken,
    NewPassword, PageId, Person, Timestamp, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

/// The role an invite gives. An owner is promoted, never invited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum InviteRole {
    Admin,
    Member,
    Guest,
}

words! { InviteRole { Admin = "admin", Member = "member", Guest = "guest" } }

impl From<InviteRole> for WorkspaceRole {
    fn from(role: InviteRole) -> Self {
        match role {
            InviteRole::Admin => Self::Admin,
            InviteRole::Member => Self::Member,
            InviteRole::Guest => Self::Guest,
        }
    }
}

/// How long an invite stays valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum InviteLifetime {
    Day,
    /// 7 days.
    Week,
    /// 30 days.
    Month,
}

impl InviteLifetime {
    #[must_use]
    pub const fn days(self) -> u16 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
        }
    }
}

/// What a guest may do with the page they are invited to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum GuestLevel {
    View,
    Comment,
    Edit,
}

impl From<GuestLevel> for AccessLevel {
    fn from(level: GuestLevel) -> Self {
        match level {
            GuestLevel::View => Self::View,
            GuestLevel::Comment => Self::Comment,
            GuestLevel::Edit => Self::Edit,
        }
    }
}

/// What an invite gives to whoever accepts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InviteGrant {
    /// Membership in the workspace.
    Workspace { role: InviteRole },
    /// One page, as a guest.
    Page { page_id: PageId, level: GuestLevel },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum InviteStatus {
    Pending,
    Expired,
    Accepted {
        at: Timestamp,
        /// `null` once that account is deleted.
        by: Option<Person>,
    },
}

/// An invite as the workspace's admins see it. The link itself is shown only when it is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Invite {
    pub id: InviteId,
    pub grant: InviteGrant,
    pub label: InviteLabel,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub status: InviteStatus,
}

wire_list! {
    /// Invites, newest first.
    InviteList of Invite, whole
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewInvite {
    pub role: InviteRole,
    pub label: InviteLabel,
    pub lifetime: InviteLifetime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedInvite {
    pub invite: Invite,
    pub link: CopyableLink,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct InviteTokenInput {
    pub token: InviteToken,
}

/// Who opened an invite link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "viewer", rename_all = "snake_case")]
pub enum InviteViewer {
    Anonymous,
    SignedIn {
        display_name: DisplayName,
    },
    /// Already in the workspace.
    Member {
        slug: WorkspaceSlug,
    },
}

/// What an invite gives, as far as its link tells before it is accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InvitePreviewGrant {
    /// Membership in the workspace. There is nothing in it for somebody who is a member.
    Workspace { role: InviteRole },
    /// Access to one page, and a place in the workspace as a guest for somebody who is not in it. Which
    /// page is not said: the link may have gone to the wrong person.
    Page,
}

impl From<InviteGrant> for InvitePreviewGrant {
    fn from(grant: InviteGrant) -> Self {
        match grant {
            InviteGrant::Workspace { role } => Self::Workspace { role },
            InviteGrant::Page { .. } => Self::Page,
        }
    }
}

/// What an invite link shows before it is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct InvitePreview {
    pub workspace_name: WorkspaceName,
    pub grant: InvitePreviewGrant,
    pub invited_by: Option<DisplayName>,
    pub expires_at: Timestamp,
    pub viewer: InviteViewer,
}

/// What a new account is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewInvitee {
    pub email: EmailAddress,
    pub display_name: DisplayName,
    pub password: NewPassword,
}

/// The account that joins. What belongs to a kind is under `with`, and not next to `kind`, so that an
/// error can say which field it is about: `account.with.email`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", content = "with", rename_all = "snake_case")]
pub enum InviteeAccount {
    /// The one that is signed in.
    Current,
    /// A new one, which is signed in afterwards.
    New(NewInvitee),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AcceptInvite {
    pub token: InviteToken,
    pub account: InviteeAccount,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    InviteList::export_all(config)?;
    NewInvite::export_all(config)?;
    CreatedInvite::export_all(config)?;
    InviteTokenInput::export_all(config)?;
    InvitePreview::export_all(config)?;
    AcceptInvite::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_accepted_invite_names_who_accepted_it() {
        let status =
            json!({ "status": "accepted", "at": "2026-12-25T15:00:00.000000Z", "by": null });
        let read: InviteStatus = serde_json::from_value(status.clone()).unwrap();
        assert!(matches!(read, InviteStatus::Accepted { by: None, .. }));
        assert_eq!(serde_json::to_value(read).unwrap(), status);
    }

    #[test]
    fn the_account_that_joins_is_tagged_and_checked() {
        let token = "ab".repeat(32);
        let accept = |account| {
            serde_json::from_value::<AcceptInvite>(json!({ "token": token, "account": account }))
        };
        let current = accept(json!({ "kind": "current" })).unwrap();
        assert_eq!(current.account, InviteeAccount::Current);
        let new = |password| {
            accept(json!({
                "kind": "new",
                "with": {
                    "email": "bob@example.org",
                    "display_name": "Bob",
                    "password": password,
                },
            }))
        };
        assert!(new("long enough").is_ok());
        assert!(new("too short").is_err());
    }
}
