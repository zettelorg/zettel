//! Signing in through a provider (OpenID Connect), and connecting an account to one.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{
    AppSignIn, ConnectionId, DisplayName, EmailAddress, GroupName, InviteRole, InviteToken,
    PasswordInput, ProviderKey, ProviderName, ReturnPath, Timestamp, UserId, WorkspaceName,
    WorkspaceSlug,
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
    /// For the desktop app on this computer, which waits for the answer. This browser is signed in to nothing by it.
    App {
        app: AppSignIn,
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
    /// Whether this ends an account that the provider's list made for the same person, and that nobody has used.
    pub replaces_unused: bool,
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
    /// A workspace would have no owner any more: see [`Loss::LastOwner`].
    LastOwner,
}

/// What somebody loses in a workspace who disconnects their account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Loss {
    /// Their place in it: a rule for a group of the provider let them in.
    Workspace,
    /// The same, but they are its only owner. Somebody else has to be made one first.
    LastOwner,
    /// Their places in these groups. A guest may not know the names, and gets none.
    Groups { names: Vec<GroupName> },
}

/// What the provider gave somebody in one workspace, by the rules for its groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ProviderGift {
    pub workspace: WorkspaceName,
    pub loss: Loss,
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
        /// What goes with the connection.
        gifts: Vec<ProviderGift>,
        /// Whether a group of the provider makes them an admin of this server, which goes as well.
        is_server_admin: bool,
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

/// What a rule does about somebody who is not in its group any more when they sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum GroupEffect {
    /// Nothing. It only lets people in who are not in the workspace, and never changes a role.
    Add,
    /// It takes back what it gave them, and nothing else. It also changes the role that it gave when it
    /// would give another one.
    Follow,
}

words! { GroupEffect { Add = "add", Follow = "follow" } }

/// People in a group of the provider join a workspace when they sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct GroupRule {
    /// As the provider writes it. `*` is everyone who signs in.
    pub group: String,
    pub workspace: WorkspaceSlug,
    pub role: InviteRole,
    pub effect: GroupEffect,
}

/// As it is written in the settings: `family=smith-family:member`, and `:follow` after it.
impl fmt::Display for GroupRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            group,
            workspace,
            role,
            effect,
        } = self;
        write!(f, "{group}={}:{}", workspace.as_str(), role.as_str())?;
        match effect {
            GroupEffect::Add => Ok(()),
            GroupEffect::Follow => write!(f, ":{}", effect.as_str()),
        }
    }
}

/// A rule puts members of a workspace who are in a group of the provider into one of its groups, and takes them out
/// again. It lets nobody into the workspace, and leaves those alone whom somebody had put in before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct GroupFill {
    /// As the provider writes it. `*` is everyone who signs in.
    pub group: String,
    pub workspace: WorkspaceSlug,
    /// The group in the workspace, letter by letter.
    pub fills: GroupName,
}

/// As it is written in the settings: `parents=smith-family:Parents`.
impl fmt::Display for GroupFill {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (workspace, fills) = (self.workspace.as_str(), self.fills.as_str());
        write!(f, "{}={workspace}:{fills}", self.group)
    }
}

/// When something that changes at the provider counts here: somebody leaves a group, gets another name, or is
/// deactivated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "count", rename_all = "snake_case")]
pub enum ProviderChanges {
    /// When they next sign in through it. The scope `offline_access`, with which the server could ask again without
    /// them, is not among those that it asks for.
    AtSignIn,
    /// The same, although the scope is there: the server has no secret key, with which it would keep what it asks with.
    WithoutSecretKey,
    /// Within minutes: the server asks about people again.
    WithinMinutes {
        /// About how many.
        people: u32,
        heard_at: Option<Timestamp>,
        /// Why nobody can be asked about right now. Nobody loses anything meanwhile.
        trouble: Option<String>,
        /// Enabled accounts that are connected, and about whom nobody can ask before they sign in again.
        others: Vec<UnlinkedAccount>,
    },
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
    pub groups: Vec<GroupFill>,
    /// How long a session that began at the provider lasts.
    pub session_days: u32,
    pub check: ProviderCheck,
    pub changes: ProviderChanges,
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
            json!({ "purpose": "app", "app": {
                "purpose": "sign_in", "challenge": token, "state": token, "port": 4000,
            } }),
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
