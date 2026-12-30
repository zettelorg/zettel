//! The audit logs: one per workspace, and one for the server.
//!
//! An entry is an enum, not free text, so nobody can write a page's title into a log that admins
//! read. The names in it are the ones admins gave.

mod apart;
mod read;

use std::fmt;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AccessListId, AiAddress, AiConnectionId, AiConnectionName, AiModelName, ApiTokenId,
    AuditAction, AuditEntryId, GroupFill, GroupId, GroupName, GroupRule, InviteId, InviteRole,
    PageId, PublicLinkId, PublicLinkSettings, SpaceId, SpaceName, TagId, TagName, TakeoverReason,
    TokenScope, TokenVia, UserId, WorkspaceId, WorkspaceName, WorkspaceRole,
};
use zettel_collab::Through;

use crate::DbError;
pub(crate) use apart::{record_apart, record_edit};
pub(crate) use read::{PAGE_ROWS, older_than, page, without_the_extra_row};

/// Something that happened in a workspace. What happens to the text of a page is written down by `record_edit`.
#[derive(Debug, Clone, Copy)]
pub enum WorkspaceAudit<'a> {
    WorkspaceRenamed {
        to: &'a WorkspaceName,
    },
    MemberJoined {
        user: UserId,
        role: WorkspaceRole,
    },
    /// A group of the sign-in provider brought them in. Somebody whom an admin has just removed can come
    /// back this way, so it has to be told apart.
    MemberJoinedByGroup {
        user: UserId,
        role: WorkspaceRole,
        rule: &'a GroupRule,
    },
    MemberRoleChanged {
        user: UserId,
        from: WorkspaceRole,
        to: WorkspaceRole,
    },
    MemberRoleChangedByGroup {
        user: UserId,
        from: WorkspaceRole,
        to: WorkspaceRole,
        rule: &'a GroupRule,
    },
    MemberRemoved {
        user: UserId,
    },
    MemberRemovedByGroup {
        user: UserId,
        rule: &'a GroupRule,
    },
    /// They disconnected their account from the provider.
    MemberDisconnected {
        user: UserId,
        rule: &'a GroupRule,
    },
    MemberLeft {
        user: UserId,
    },
    OwnerRecovered {
        user: UserId,
    },
    GroupCreated {
        group: GroupId,
        name: &'a GroupName,
    },
    GroupRenamed {
        group: GroupId,
        to: &'a GroupName,
    },
    GroupDeleted {
        group: GroupId,
        name: &'a GroupName,
    },
    GroupMemberAdded {
        user: UserId,
        group: &'a GroupName,
    },
    GroupMemberAddedByGroup {
        user: UserId,
        rule: &'a GroupFill,
    },
    GroupMemberRemoved {
        user: UserId,
        group: &'a GroupName,
    },
    GroupMemberRemovedByGroup {
        user: UserId,
        rule: &'a GroupFill,
    },
    GroupMemberDisconnected {
        user: UserId,
        rule: &'a GroupFill,
    },
    InviteCreated {
        invite: InviteId,
        role: InviteRole,
    },
    InviteLinkRenewed {
        invite: InviteId,
    },
    InviteRevoked {
        invite: InviteId,
    },
    PageInviteCreated {
        invite: InviteId,
    },
    PageInviteLinkRenewed {
        invite: InviteId,
    },
    PageInviteRevoked {
        invite: InviteId,
    },
    TokenCreated {
        token: ApiTokenId,
        scope: TokenScope,
    },
    TokenRevoked {
        token: ApiTokenId,
    },
    SpaceCreated {
        space: SpaceId,
        name: &'a SpaceName,
    },
    SpaceRenamed {
        space: SpaceId,
        to: &'a SpaceName,
    },
    SpaceDeleted {
        space: SpaceId,
        name: &'a SpaceName,
    },
    SpaceAccessChanged {
        space: SpaceId,
    },
    PrivateSpaceReturned {
        owner: UserId,
    },
    /// It cannot be brought back.
    TagDeleted {
        tag: TagId,
        name: &'a TagName,
    },
    /// The model, and where the text goes.
    AssistantSwitchedOn {
        model: &'a AiModelName,
        origin: &'a AiAddress,
    },
    AssistantSwitchedOff,
    /// By an admin of the server, with what the workspace used.
    AssistantTakenAway {
        model: &'a AiModelName,
        origin: &'a AiAddress,
    },
    /// By an admin of the server, with where the text goes now.
    AssistantMoved {
        model: &'a AiModelName,
        origin: &'a AiAddress,
    },
    SpaceOpenedToAssistant {
        space: SpaceId,
    },
    SpaceClosedToAssistant {
        space: SpaceId,
    },
    AccessTakenOver {
        list: AccessListId,
        reason: &'a TakeoverReason,
    },
    /// The lines about a link say what it shows and until when, and not its name: somebody with full access
    /// to a page chose that, and the admins who read the log need not be able to open the page.
    PublicLinkCreated {
        page: PageId,
        settings: &'a PublicLinkSettings,
    },
    PublicLinkChanged {
        page: PageId,
        settings: &'a PublicLinkSettings,
    },
    /// A link got a new address, which whoever asked for it has now. The line says which link, as the one after
    /// it does.
    PublicLinkRenewed {
        page: PageId,
        link: PublicLinkId,
    },
    /// Somebody had the address of a link shown again. A page has several links, and this hands out the secret
    /// of one: the line says which, by its id, which gives nothing away. The name of a link is in no line.
    PublicLinkAddressShown {
        page: PageId,
        link: PublicLinkId,
    },
    PublicLinkEnded {
        page: PageId,
        why: LinkEnd,
    },
    PublicLinksTurnedOn,
    PublicLinksTurnedOff,
    /// A comment that somebody else wrote.
    CommentRemoved {
        page: PageId,
    },
    ThreadRemoved {
        page: PageId,
    },
}

/// Why a public link ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkEnd {
    /// Somebody with full access to the page ended it.
    Withdrawn,
    /// At the date that it had from the beginning.
    Expired,
    PageTrashed,
    /// Whoever kept it has no full access to the page any more, or is not in the workspace.
    KeeperLostAccess,
    KeeperDisabled,
    /// Whoever kept it chose a new password with a reset link.
    PasswordReset,
    /// An admin turned all links off.
    TurnedOff,
}

impl LinkEnd {
    /// As the log says it.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Withdrawn => "withdrawn",
            Self::Expired => "expired",
            Self::PageTrashed => "page_trashed",
            Self::KeeperLostAccess => "keeper_lost_access",
            Self::KeeperDisabled => "keeper_disabled",
            Self::PasswordReset => "password_reset",
            Self::TurnedOff => "turned_off",
        }
    }
}

/// `page_and_below, until 2027-01-31T23:00:00.000000Z`
fn described(settings: &PublicLinkSettings) -> String {
    let shows = settings.shows.as_str();
    let ends_at = settings
        .ends_at
        .and_then(|at| serde_json::to_value(at).ok());
    match ends_at.as_ref().and_then(|at| at.as_str()) {
        Some(at) => format!("{shows}, until {at}"),
        None => shows.to_owned(),
    }
}

/// Something that happened to accounts or to whole workspaces.
#[derive(Debug, Clone, Copy)]
pub enum InstanceAudit<'a> {
    InstanceClaimed {
        by: UserId,
    },
    WorkspaceCreated {
        workspace: WorkspaceId,
        name: &'a WorkspaceName,
    },
    /// All that is left of a workspace: its own log goes with it.
    WorkspaceDeleted {
        workspace: WorkspaceId,
        name: &'a WorkspaceName,
        /// Those in the trash as well, whoever could see them.
        pages: u64,
        members: u64,
    },
    UserDisabled {
        user: UserId,
    },
    UserEnabled {
        user: UserId,
    },
    UserMadeAdmin {
        user: UserId,
    },
    UserAdminRemoved {
        user: UserId,
    },
    ResetLinkCreated {
        user: UserId,
    },
    PasswordReset {
        user: UserId,
    },
    /// By signing in through the provider.
    SsoAccountCreated {
        user: UserId,
    },
    SsoConnected {
        user: UserId,
    },
    SsoDisconnected {
        user: UserId,
    },
    /// The provider says that the person is in the group of admins, and did not say so before.
    SsoAdminGranted {
        user: UserId,
    },
    SsoAdminRevoked {
        user: UserId,
    },
    /// The provider has let the person go, and the account is disabled until they sign in there again.
    SsoAccountDisabled {
        user: UserId,
    },
    SsoAccountEnabled {
        user: UserId,
    },
    /// A connection to a provider of language models, and where it goes. Never its key.
    AiConnectionAdded {
        id: AiConnectionId,
        name: &'a AiConnectionName,
        origin: &'a AiAddress,
    },
    AiConnectionChanged {
        id: AiConnectionId,
        name: &'a AiConnectionName,
        origin: &'a AiAddress,
    },
    AiConnectionKeyChanged {
        id: AiConnectionId,
        name: &'a AiConnectionName,
    },
    AiConnectionDeleted {
        id: AiConnectionId,
        name: &'a AiConnectionName,
    },
}

/// Who did it. Not to be mixed up with the account it was done to, which is in the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Account(UserId),
    /// Someone with access to the machine.
    CommandLine,
    /// The sign-in provider, when this server asked it.
    Provider,
}

impl Actor {
    fn id(self) -> Option<Uuid> {
        match self {
            Self::Account(user) => Some(user.0),
            Self::CommandLine | Self::Provider => None,
        }
    }
}

/// The columns both logs share.
pub(crate) struct Line {
    pub(crate) action: AuditAction,
    pub(crate) subject: Uuid,
    pub(crate) detail: Option<String>,
}

fn plain(action: AuditAction, subject: Uuid) -> Line {
    Line {
        action,
        subject,
        detail: None,
    }
}

fn detailed(action: AuditAction, subject: Uuid, detail: &str) -> Line {
    Line {
        detail: Some(detail.to_owned()),
        ..plain(action, subject)
    }
}

impl WorkspaceAudit<'_> {
    /// What to write. `WorkspaceTx::audit` does the writing, because only a transaction knows who is
    /// behind it.
    pub(crate) fn line(&self, workspace: WorkspaceId) -> Line {
        use AuditAction as A;
        match *self {
            Self::WorkspaceRenamed { to } => {
                detailed(A::WorkspaceRenamed, workspace.0, to.as_str())
            }
            Self::MemberJoined { user, role } => detailed(A::MemberJoined, user.0, role.as_str()),
            Self::MemberJoinedByGroup { user, role, rule } => {
                let what = by_rule(role.as_str(), rule);
                detailed(A::MemberJoinedByGroup, user.0, &what)
            }
            Self::MemberRoleChanged { user, from, to } => {
                let change = format!("{} → {}", from.as_str(), to.as_str());
                detailed(A::MemberRoleChanged, user.0, &change)
            }
            Self::MemberRoleChangedByGroup {
                user,
                from,
                to,
                rule,
            } => {
                let change = format!("{} → {}", from.as_str(), to.as_str());
                let what = by_rule(&change, rule);
                detailed(A::MemberRoleChangedByGroup, user.0, &what)
            }
            Self::MemberRemoved { user } => plain(A::MemberRemoved, user.0),
            Self::MemberRemovedByGroup { user, rule } => {
                detailed(A::MemberRemovedByGroup, user.0, &rule.to_string())
            }
            Self::MemberDisconnected { user, rule } => {
                detailed(A::MemberDisconnected, user.0, &rule.to_string())
            }
            Self::MemberLeft { user } => plain(A::MemberLeft, user.0),
            Self::OwnerRecovered { user } => plain(A::OwnerRecovered, user.0),
            Self::GroupCreated { group, name } => detailed(A::GroupCreated, group.0, name.as_str()),
            Self::GroupRenamed { group, to } => detailed(A::GroupRenamed, group.0, to.as_str()),
            Self::GroupDeleted { group, name } => detailed(A::GroupDeleted, group.0, name.as_str()),
            Self::GroupMemberAdded { user, group } => {
                detailed(A::GroupMemberAdded, user.0, group.as_str())
            }
            Self::GroupMemberRemoved { user, group } => {
                detailed(A::GroupMemberRemoved, user.0, group.as_str())
            }
            // Such a rule has the name of the group in it.
            Self::GroupMemberAddedByGroup { user, rule } => {
                detailed(A::GroupMemberAddedByGroup, user.0, &rule.to_string())
            }
            Self::GroupMemberRemovedByGroup { user, rule } => {
                detailed(A::GroupMemberRemovedByGroup, user.0, &rule.to_string())
            }
            Self::GroupMemberDisconnected { user, rule } => {
                detailed(A::GroupMemberDisconnected, user.0, &rule.to_string())
            }
            Self::InviteCreated { invite, role } => {
                detailed(A::InviteCreated, invite.0, role.as_str())
            }
            Self::InviteLinkRenewed { invite } => plain(A::InviteLinkRenewed, invite.0),
            Self::InviteRevoked { invite } => plain(A::InviteRevoked, invite.0),
            Self::PageInviteCreated { invite } => plain(A::PageInviteCreated, invite.0),
            Self::PageInviteLinkRenewed { invite } => plain(A::PageInviteLinkRenewed, invite.0),
            Self::PageInviteRevoked { invite } => plain(A::PageInviteRevoked, invite.0),
            Self::TokenCreated { token, scope } => {
                detailed(A::TokenCreated, token.0, scope.as_str())
            }
            Self::TokenRevoked { token } => plain(A::TokenRevoked, token.0),
            Self::SpaceCreated { space, name } => detailed(A::SpaceCreated, space.0, name.as_str()),
            Self::SpaceRenamed { space, to } => detailed(A::SpaceRenamed, space.0, to.as_str()),
            Self::SpaceDeleted { space, name } => detailed(A::SpaceDeleted, space.0, name.as_str()),
            Self::SpaceAccessChanged { space } => plain(A::SpaceAccessChanged, space.0),
            Self::PrivateSpaceReturned { owner } => plain(A::PrivateSpaceReturned, owner.0),
            Self::TagDeleted { tag, name } => detailed(A::TagDeleted, tag.0, name.as_str()),
            Self::AssistantSwitchedOn { model, origin } => detailed(
                A::AssistantSwitchedOn,
                workspace.0,
                &at(model.as_str(), origin),
            ),
            Self::AssistantTakenAway { model, origin } => detailed(
                A::AssistantTakenAway,
                workspace.0,
                &at(model.as_str(), origin),
            ),
            Self::AssistantMoved { model, origin } => {
                detailed(A::AssistantMoved, workspace.0, &at(model.as_str(), origin))
            }
            Self::AssistantSwitchedOff => plain(A::AssistantSwitchedOff, workspace.0),
            Self::SpaceOpenedToAssistant { space } => plain(A::SpaceOpenedToAssistant, space.0),
            Self::SpaceClosedToAssistant { space } => plain(A::SpaceClosedToAssistant, space.0),
            Self::AccessTakenOver { list, reason } => {
                detailed(A::AccessTakenOver, list.0, reason.as_str())
            }
            Self::PublicLinkCreated { page, settings } => {
                detailed(A::PublicLinkCreated, page.0, &described(settings))
            }
            Self::PublicLinkChanged { page, settings } => {
                detailed(A::PublicLinkChanged, page.0, &described(settings))
            }
            Self::PublicLinkRenewed { page, link } => {
                detailed(A::PublicLinkRenewed, page.0, &link.0.to_string())
            }
            Self::PublicLinkAddressShown { page, link } => {
                detailed(A::PublicLinkAddressShown, page.0, &link.0.to_string())
            }
            Self::PublicLinkEnded { page, why } => {
                detailed(A::PublicLinkEnded, page.0, why.as_str())
            }
            Self::PublicLinksTurnedOn => plain(A::PublicLinksTurnedOn, workspace.0),
            Self::PublicLinksTurnedOff => plain(A::PublicLinksTurnedOff, workspace.0),
            Self::CommentRemoved { page } => plain(A::CommentRemoved, page.0),
            Self::ThreadRemoved { page } => plain(A::ThreadRemoved, page.0),
        }
    }
}

/// What a rule for a group of the provider did, and which one it was.
fn by_rule(what: &str, rule: &impl fmt::Display) -> String {
    format!("{what} ({rule})")
}

/// A connection or a model, and where it is.
fn at(name: &str, origin: &AiAddress) -> String {
    format!("{name} ({})", origin.as_str())
}

/// Such as `1 page` and `2 pages`.
fn counted(count: u64, one: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {one}{plural}")
}

impl InstanceAudit<'_> {
    /// Writes the entry to the server's log, in the transaction it is about.
    pub(crate) async fn record(
        &self,
        conn: &mut PgConnection,
        actor: Actor,
    ) -> Result<(), DbError> {
        let line = self.line();
        sqlx::query(
            "INSERT INTO instance_audit_log (id, actor_id, action, subject_id, detail)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(AuditEntryId::generate().0)
        .bind(actor.id())
        .bind(line.action.as_str())
        .bind(line.subject)
        .bind(line.detail)
        .execute(conn)
        .await?;
        Ok(())
    }

    fn line(&self) -> Line {
        use AuditAction as A;
        match *self {
            Self::InstanceClaimed { by } => plain(A::InstanceClaimed, by.0),
            Self::WorkspaceCreated { workspace, name } => {
                detailed(A::WorkspaceCreated, workspace.0, name.as_str())
            }
            Self::WorkspaceDeleted {
                workspace,
                name,
                pages,
                members,
            } => {
                let (pages, members) = (counted(pages, "page"), counted(members, "member"));
                let what = format!("{} ({pages}, {members})", name.as_str());
                detailed(A::WorkspaceDeleted, workspace.0, &what)
            }
            Self::UserDisabled { user } => plain(A::UserDisabled, user.0),
            Self::UserEnabled { user } => plain(A::UserEnabled, user.0),
            Self::UserMadeAdmin { user } => plain(A::UserMadeAdmin, user.0),
            Self::UserAdminRemoved { user } => plain(A::UserAdminRemoved, user.0),
            Self::ResetLinkCreated { user } => plain(A::ResetLinkCreated, user.0),
            Self::PasswordReset { user } => plain(A::PasswordReset, user.0),
            Self::SsoAccountCreated { user } => plain(A::SsoAccountCreated, user.0),
            Self::SsoConnected { user } => plain(A::SsoConnected, user.0),
            Self::SsoDisconnected { user } => plain(A::SsoDisconnected, user.0),
            Self::SsoAdminGranted { user } => plain(A::SsoAdminGranted, user.0),
            Self::SsoAdminRevoked { user } => plain(A::SsoAdminRevoked, user.0),
            Self::SsoAccountDisabled { user } => plain(A::SsoAccountDisabled, user.0),
            Self::SsoAccountEnabled { user } => plain(A::SsoAccountEnabled, user.0),
            Self::AiConnectionAdded { id, name, origin } => {
                detailed(A::AiConnectionAdded, id.0, &at(name.as_str(), origin))
            }
            Self::AiConnectionChanged { id, name, origin } => {
                detailed(A::AiConnectionChanged, id.0, &at(name.as_str(), origin))
            }
            Self::AiConnectionKeyChanged { id, name } => {
                detailed(A::AiConnectionKeyChanged, id.0, name.as_str())
            }
            Self::AiConnectionDeleted { id, name } => {
                detailed(A::AiConnectionDeleted, id.0, name.as_str())
            }
        }
    }
}

/// The words of `audit_log.via`. A program has the word of its [`TokenVia`].
pub(crate) const VIA_SESSION: &str = "session";
pub(crate) const VIA_REST: &str = TokenVia::Rest.as_str();
pub(crate) const VIA_MCP: &str = TokenVia::Mcp.as_str();

/// How `audit_log.via` says that somebody came in: with a program, or without one.
pub(crate) fn via_of(through: Option<Through>) -> &'static str {
    through.map_or(VIA_SESSION, |it| it.via.as_str())
}
