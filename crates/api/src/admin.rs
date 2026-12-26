//! The accounts on this server, for its admins.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{DisplayName, EmailAddress, Timestamp, UserId};

/// Whether an account can sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AccountStatus {
    Enabled,
    Disabled { at: Timestamp },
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

/// A link that is shown once. Its secret is in the fragment, as in
/// `https://notes.example.org/reset#…`, which browsers do not send to servers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CopyableLink {
    pub url: String,
    pub expires_at: Timestamp,
}

/// Without the URL, which holds a secret.
impl fmt::Debug for CopyableLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CopyableLink")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AdminUser::export_all(config)?;
    UpdateUser::export_all(config)?;
    CopyableLink::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_status_is_tagged_and_carries_its_data() {
        let json = json!({ "status": "disabled", "at": "2026-12-25T15:00:00.000000Z" });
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
