//! Signing in through a provider (OpenID Connect), and connecting an account to one.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{
    ConnectionId, DisplayName, EmailAddress, InviteRole, InviteToken, PasswordInput, ProviderKey,
    ProviderName, ReturnPath, Timestamp, UserId, WorkspaceSlug,
};

/// Whose password signs them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PasswordSignIn {
    Everyone,
    /// Only that of admins whom another admin made one, so there is a way in while the provider is
    /// down. Everyone else has to use the provider.
    Admins,
}

words! { PasswordSignIn { Everyone = "everyone", Admins = "admins" } }

/// Who gets an account by signing in through a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewAccounts {
    /// Only somebody who opened an invite.
    Invited,
    /// Whoever the provider lets through.
    Anyone,
}

words! { NewAccounts { Invited = "invited", Anyone = "anyone" } }

/// A provider people can sign in through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SsoProvider {
    pub key: ProviderKey,
    pub name: ProviderName,
    /// Where people end their session at the provider. `null` until the provider was reached once,
    /// or if it has no such page.
    pub sign_out_url: Option<String>,
}

/// What the sign-in page offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SignInMethods {
    pub password: PasswordSignIn,
    pub new_accounts: NewAccounts,
    pub providers: Vec<SsoProvider>,
    /// The provider to go to without asking first.
    pub redirect_to: Option<ProviderKey>,
}

/// What somebody wants from the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "purpose", rename_all = "snake_case")]
pub enum StartSso {
    SignIn {
        return_to: ReturnPath,
    },
    /// The same, but the provider has to ask who it is: proof for something that needs a recent
    /// sign-in.
    Again {
        return_to: ReturnPath,
    },
    /// Accept an invite, with a new account if there is none.
    Invite {
        token: InviteToken,
    },
    /// Connect the signed-in account.
    Link,
    /// Connect the account with this password, and sign in to it. Only where passwords alone no
    /// longer sign everybody in.
    PasswordLink {
        email: EmailAddress,
        password: PasswordInput,
    },
}

/// Where to send the browser. The address belongs to this browser and this attempt.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SsoRedirect {
    pub url: String,
}

/// Without the address: whoever holds it could finish the sign-in with an account of their own.
impl fmt::Debug for SsoRedirect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SsoRedirect(..)")
    }
}

/// Why a sign-in through a provider ended without one. It is in the address the browser comes back
/// to: `/login?sso=…`, or `/account/security?sso=…` when connecting an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SsoFailure {
    /// Nobody has claimed this server yet. Its first admin gets a password.
    SetupRequired,
    /// The person stopped at the provider, or it did not let them through.
    Cancelled,
    /// The attempt is unknown, too old, used already, or began in another browser.
    Expired,
    /// The provider did not ask who it is again, and this needed it to.
    NotFresh,
    ProviderUnavailable,
    /// The provider's answer cannot be used. The server's log says why.
    ProviderRefused,
    /// Nobody here is connected to this person, and they were not invited.
    NoAccount,
    /// A new account needs an email address, and the provider sent none that can be used.
    EmailMissing,
    /// An account has this email address. Sign in to it, then connect it.
    EmailTaken,
    AccountDisabled,
    /// One of the two is connected already: the account, or the person at the provider.
    AlreadyLinked,
    InviteInvalid,
    /// This server failed. Its log says why.
    ServerTrouble,
}

words! {
    SsoFailure {
        SetupRequired = "setup_required",
        Cancelled = "cancelled",
        Expired = "expired",
        NotFresh = "not_fresh",
        ProviderUnavailable = "provider_unavailable",
        ProviderRefused = "provider_refused",
        NoAccount = "no_account",
        EmailMissing = "email_missing",
        EmailTaken = "email_taken",
        AccountDisabled = "account_disabled",
        AlreadyLinked = "already_linked",
        InviteInvalid = "invite_invalid",
        ServerTrouble = "server_trouble",
    }
}

/// What a yes does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    /// Connects the account that is signed in.
    Link,
    /// Connects the account, and signs in to it.
    SignIn,
}

/// The question before an account is connected. Nothing is connected without a yes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PendingConnection {
    pub id: ConnectionId,
    pub kind: ConnectionKind,
    pub provider: ProviderName,
    /// What the provider says, if it says anything.
    pub provider_email: Option<String>,
    pub account_email: EmailAddress,
}

/// A yes, and to which question. Another tab may have asked a newer one meanwhile, about another account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ConfirmConnection {
    pub id: ConnectionId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PasswordState {
    Set,
    NotSet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Disconnect {
    Allowed,
    /// The account could not be opened any more.
    OnlyWayIn,
}

/// Whether an account is connected to a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LinkState {
    NotLinked,
    Linked {
        /// What the provider said last, for people to recognize the connection by.
        email: Option<String>,
        last_used_at: Option<Timestamp>,
        disconnect: Disconnect,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ProviderLink {
    pub provider: ProviderKey,
    pub name: ProviderName,
    pub link: LinkState,
}

/// The ways into one's own account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AccountSignIn {
    pub password: PasswordState,
    pub providers: Vec<ProviderLink>,
}

/// Whether the provider answers the way it should.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ProviderCheck {
    Working,
    Failing { reason: String },
}

/// People in a group of the provider join a workspace when they sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct GroupRule {
    /// As the provider writes it. `*` is everyone who signs in.
    pub group: String,
    pub workspace: WorkspaceSlug,
    pub role: InviteRole,
}

/// How a provider is set up, for this server's admins. The client secret is not in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SsoSettings {
    pub key: ProviderKey,
    pub name: ProviderName,
    pub issuer: String,
    /// The name of this server at the provider.
    pub client: String,
    /// To enter at the provider, as the address it sends browsers back to.
    pub redirect_uri: String,
    /// To enter at the provider, as the address it announces ended sessions to.
    pub logout_uri: String,
    pub new_accounts: NewAccounts,
    /// The group whose members are admins of this server.
    pub admin_group: Option<String>,
    pub workspaces: Vec<GroupRule>,
    /// How long a session that began at the provider lasts.
    pub session_days: u32,
    pub check: ProviderCheck,
}

/// An account that nobody has connected to the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UnlinkedAccount {
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub email: EmailAddress,
}

/// Single sign-on, for this server's admins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SsoOverview {
    pub password: PasswordSignIn,
    pub providers: Vec<SsoSettings>,
    /// Enabled accounts that are not connected, without those whom another admin made an admin.
    pub unlinked: Vec<UnlinkedAccount>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SignInMethods::export_all(config)?;
    StartSso::export_all(config)?;
    SsoRedirect::export_all(config)?;
    SsoFailure::export_all(config)?;
    PendingConnection::export_all(config)?;
    ConfirmConnection::export_all(config)?;
    AccountSignIn::export_all(config)?;
    SsoOverview::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_purpose_carries_only_what_it_needs() {
        let token = "ab".repeat(32);
        for good in [
            json!({ "purpose": "sign_in", "return_to": "/w/family" }),
            json!({ "purpose": "again", "return_to": "/account/security" }),
            json!({ "purpose": "invite", "token": token }),
            json!({ "purpose": "link" }),
            json!({ "purpose": "password_link", "email": "ana@example.org", "password": "x" }),
        ] {
            let start: StartSso = serde_json::from_value(good.clone()).unwrap();
            assert_eq!(serde_json::to_value(start).unwrap(), good);
        }
        for bad in [
            json!({ "purpose": "sign_in" }),
            json!({ "purpose": "sign_in", "return_to": "https://evil.test" }),
            json!({ "purpose": "invite", "token": "x" }),
            json!({ "purpose": "password_link", "email": "ana@example.org" }),
        ] {
            assert!(serde_json::from_value::<StartSso>(bad).is_err());
        }
    }

    #[test]
    fn nothing_that_lets_somebody_in_is_shown_by_debug() {
        let start = json!({
            "purpose": "password_link", "email": "ana@example.org", "password": "SECRET",
        });
        let start: StartSso = serde_json::from_value(start).unwrap();
        let invite: StartSso =
            serde_json::from_value(json!({ "purpose": "invite", "token": "ab".repeat(32) }))
                .unwrap();
        let redirect = SsoRedirect {
            url: "https://auth.example.test/?state=SECRET".to_owned(),
        };
        let shown = format!("{start:?} {invite:?} {redirect:?}");
        assert!(shown.contains("ana@example.org"), "{shown}");
        assert!(!shown.contains("SECRET"), "{shown}");
        assert!(!shown.contains("abab"), "{shown}");
    }
}
