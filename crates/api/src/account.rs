//! Setting the server up, signing in, and one's own account.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::words::words;
use crate::{
    DisplayName, EmailAddress, NewPassword, Offered, PasswordInput, ResetToken, SessionId,
    SetupToken, Timestamp, UserId, WorkspaceId, WorkspaceName, WorkspaceSlug, WorkspaceSummary,
};

/// What an account may do on the whole server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum InstanceRole {
    User,
    /// Manages accounts, and creates as many workspaces as they like.
    Admin,
}

words! { InstanceRole { User = "user", Admin = "admin" } }

/// Who is using this browser. The UI asks for it first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionState {
    /// Nobody has claimed this server yet.
    SetupRequired,
    /// Nobody is signed in.
    Anonymous,
    Authenticated {
        me: Me,
    },
}

/// The signed-in account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Me {
    pub user_id: UserId,
    pub email: EmailAddress,
    pub display_name: DisplayName,
    pub instance_role: InstanceRole,
    /// Every workspace the account is a member of, by name.
    pub workspaces: Vec<WorkspaceSummary>,
    pub new_workspaces: NewWorkspaces,
    /// `off`: the admin of the server has turned every AI feature off (`ZETTEL_AI`), and there is nothing to show of
    /// one.
    // A server from before this setting says nothing about it, and had no way to turn it off.
    #[serde(default)]
    #[schema(required = true)]
    pub ai: Offered,
    /// A model on another computer reads the pages for search by meaning. It can be out of memory there, so whoever opens the
    /// search asks where the text goes, which has it loaded by the time that they have typed.
    #[serde(default)]
    #[schema(required = true)]
    pub searched_elsewhere: bool,
}

/// Whether the account can create another workspace now, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NewWorkspaces {
    Allowed,
    /// It has created `limit` of them, and one person cannot have more.
    LimitReached {
        limit: u32,
    },
    /// On this server only its admins create workspaces.
    OnlyAdmins,
    /// The admins of this server have not let it in as more than a guest: it came as one, or to a
    /// workspace that somebody else made.
    NotLetIn,
}

/// Makes the first account, an admin, and its first workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ClaimInstance {
    pub token: SetupToken,
    pub email: EmailAddress,
    pub display_name: DisplayName,
    pub password: NewPassword,
    pub workspace_name: WorkspaceName,
}

/// What somebody signs in with, which decides how long the session lasts: `browser` up to 180 days, and
/// `command_line` 12 hours, because its secret is in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SessionKind {
    Browser,
    CommandLine,
}

words! { SessionKind { Browser = "browser", CommandLine = "command_line" } }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LoginRequest {
    pub email: EmailAddress,
    pub password: PasswordInput,
    pub kind: SessionKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ResetPassword {
    pub token: ResetToken,
    pub password: NewPassword,
}

/// Whether an account can be signed in to once its password has been reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ResetAccount {
    Enabled,
    /// An admin has to enable it first.
    Disabled,
}

/// The password is set. Nobody is signed in by that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PasswordResetDone {
    pub account: ResetAccount,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UpdateProfile {
    pub display_name: DisplayName,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangePassword {
    pub current: PasswordInput,
    pub new: NewPassword,
}

/// Whether a session is the one that asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SessionDevice {
    This,
    Other,
}

/// A browser that is signed in to the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SessionInfo {
    pub id: SessionId,
    pub device: SessionDevice,
    pub created_at: Timestamp,
    pub last_seen_at: Timestamp,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

/// What becomes of a workspace when somebody in it deletes their account.
///
/// - `stays`: it goes on without them. Their private pages there go to the trash, and are gone for good after 30 days.
/// - `goes`: nobody else is in it. Nobody can open it any more, and it is gone for good after 30 days.
/// - `needs_owner`: others are in it, and nobody else owns it. The account cannot be deleted before somebody does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceAfter {
    Stays,
    Goes,
    NeedsOwner,
}

/// A workspace that somebody leaves with their account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LeftWorkspace {
    pub id: WorkspaceId,
    pub name: WorkspaceName,
    pub slug: WorkspaceSlug,
    pub after: WorkspaceAfter,
}

/// What would become of the workspaces of an account if it were deleted now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AccountDeletion {
    /// By name.
    pub workspaces: Vec<LeftWorkspace>,
}

wire_list! {
    /// The sessions of an account.
    SessionList of SessionInfo, whole
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SessionState::export_all(config)?;
    ClaimInstance::export_all(config)?;
    LoginRequest::export_all(config)?;
    ResetPassword::export_all(config)?;
    PasswordResetDone::export_all(config)?;
    UpdateProfile::export_all(config)?;
    ChangePassword::export_all(config)?;
    AccountDeletion::export_all(config)?;
    SessionList::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_state_is_tagged_with_its_name() {
        for (state, want) in [
            (
                SessionState::SetupRequired,
                json!({ "state": "setup_required" }),
            ),
            (SessionState::Anonymous, json!({ "state": "anonymous" })),
        ] {
            assert_eq!(serde_json::to_value(&state).unwrap(), want);
            assert_eq!(serde_json::from_value::<SessionState>(want).unwrap(), state);
        }
    }

    #[test]
    fn requests_with_secrets_can_be_logged() {
        let claim: ClaimInstance = serde_json::from_value(json!({
            "token": "ab".repeat(32),
            "email": "Ana@example.org",
            "display_name": " Ana ",
            "password": "correct horse",
            "workspace_name": "Family",
        }))
        .unwrap();
        let shown = format!("{claim:?}");
        assert!(shown.contains("ana@example.org"), "{shown}");
        assert!(
            !shown.contains("horse") && !shown.contains("abab"),
            "{shown}"
        );
    }

    #[test]
    fn a_refused_password_is_not_repeated() {
        let error = serde_json::from_value::<ChangePassword>(json!({
            "current": "",
            "new": "secret",
        }))
        .unwrap_err()
        .to_string();
        assert!(error.contains("password must be 10 to 200"), "{error}");
        assert!(!error.contains("secret"), "{error}");
    }
}
