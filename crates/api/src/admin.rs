//! The accounts on this server, for its admins.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::words::words;
use crate::{
    DisplayName, EmailAddress, Person, SecretUrl, Timestamp, UserId, WorkspaceId, WorkspaceName,
    WorkspaceSlug,
};

/// Whether an account can sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AccountStatus {
    Enabled,
    Disabled { at: Timestamp, by: DisabledBy },
}

/// Who disabled an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum DisabledBy {
    /// An admin of the server, who alone can enable it again.
    Admin,
    /// The sign-in provider has let the person go. The account is enabled again when they sign in there, when the
    /// provider knows them again as the server asks, or by an admin.
    Provider,
}

/// What an account may do on the whole server, and who says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AccountRole {
    User,
    /// Another admin made it one. Also when the provider says the same.
    Admin,
    /// Only the provider's group makes it one, and only in sessions that began at the provider.
    AdminByProvider,
}

words! { AccountRole { User = "user", Admin = "admin", AdminByProvider = "admin_by_provider" } }

/// An account as an instance admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AdminUser {
    pub id: UserId,
    pub email: EmailAddress,
    pub display_name: DisplayName,
    pub instance_role: AccountRole,
    pub account: AccountStatus,
    pub created_at: Timestamp,
    /// The latest use of any of the account's sessions that still exist.
    pub last_seen_at: Option<Timestamp>,
}

wire_list! {
    /// All accounts of the server, by name.
    AdminUserList of AdminUser, whole
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum UserChange {
    /// Signs the account out everywhere and stops its tokens.
    Disable,
    Enable,
    MakeAdmin,
    RemoveAdmin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UpdateUser {
    pub change: UserChange,
}

/// A workspace as an instance admin sees it, who need not be in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AdminWorkspace {
    pub id: WorkspaceId,
    pub name: WorkspaceName,
    pub slug: WorkspaceSlug,
    /// Who made it, whoever owns it now; `null` if nobody can say.
    pub made_by: Option<Person>,
    pub created_at: Timestamp,
    /// Guests included.
    pub members: u32,
    /// The room that its files take, in MiB, rounded up.
    pub files_mib: u32,
}

wire_list! {
    /// All workspaces of the server, by name.
    AdminWorkspaceList of AdminWorkspace, whole
}

/// A link that is shown once. Its secret is in the fragment, as in
/// `https://notes.example.org/reset#…`, which browsers do not send to servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CopyableLink {
    pub url: SecretUrl,
    pub expires_at: Timestamp,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AdminUserList::export_all(config)?;
    UpdateUser::export_all(config)?;
    AdminWorkspaceList::export_all(config)?;
    CopyableLink::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_status_is_tagged_and_carries_its_data() {
        let json =
            json!({ "status": "disabled", "at": "2026-12-25T15:00:00.000000Z", "by": "admin" });
        let status: AccountStatus = serde_json::from_value(json.clone()).unwrap();
        assert!(matches!(status, AccountStatus::Disabled { .. }));
        assert_eq!(serde_json::to_value(status).unwrap(), json);
        assert_eq!(
            serde_json::to_value(AccountStatus::Enabled).unwrap(),
            json!({ "status": "enabled" })
        );
    }

    #[test]
    fn a_link_is_not_shown_by_debug() {
        let link: CopyableLink = serde_json::from_value(json!({
            "url": "https://example.org/reset#secret",
            "expires_at": "2026-12-25T15:00:00.000000Z",
        }))
        .unwrap();
        let shown = format!("{link:?}");
        assert!(shown.contains("expires_at"), "{shown}");
        assert!(!shown.contains("secret"), "{shown}");
    }
}
