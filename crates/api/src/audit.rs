//! Who did what: one log per workspace, and one for the server.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::words::words;
use crate::{AuditEntryId, Person, Timestamp, TokenName};

/// Everything that is logged. Sharing a single page with people is not: the line itself would tell an admin
/// that a private page exists. A public link is, because it opens a page to anybody.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    // The server's log.
    InstanceClaimed,
    WorkspaceCreated,
    WorkspaceDeleted,
    UserDisabled,
    UserEnabled,
    /// By the person or by an admin. Nothing says any more who it was.
    UserDeleted,
    UserMadeAdmin,
    UserAdminRemoved,
    ResetLinkCreated,
    PasswordReset,
    /// Somebody new signed in through the provider, which made their account.
    SsoAccountCreated,
    SsoConnected,
    SsoDisconnected,
    /// The provider's list had made this account, nobody has used it, and its person has connected another one.
    SsoAccountGivenUp,
    /// A connection to a provider of language models.
    AiConnectionAdded,
    AiConnectionChanged,
    /// Another key was entered, or it was taken out.
    AiConnectionKeyChanged,
    /// Another model than the one that comes with the server reads the pages for search by meaning.
    MeaningModelChosen,
    /// The one that comes with the server reads them again.
    MeaningModelBuiltIn,
    AiConnectionDeleted,
    /// The provider's group makes the account an admin, in sessions that begin there.
    SsoAdminGranted,
    SsoAdminRevoked,
    /// The provider has let the person go.
    SsoAccountDisabled,
    /// The same person signed in there again, or the provider knew them again when the server asked.
    SsoAccountEnabled,
    /// A rule about a group of the provider was set in the browser. `detail` is the rule.
    SsoRuleAdded,
    SsoRuleChanged,
    SsoRuleRemoved,
    /// A rule gave somebody something, or took it back: `detail` says what, and by which rule.
    SsoRuleApplied,
    /// The provider may tell this server about people and groups by itself from then on (SCIM), with a new secret.
    ScimSecretMade,
    ScimTurnedOff,
    /// The provider's list would have taken something from many people at once. `detail` says whether an admin let it.
    ScimHeldDecided,
    // A workspace's log.
    WorkspaceRenamed,
    MemberJoined,
    /// A group of the provider did it: when they signed in there, when the server asked about them again, or when an
    /// admin of the server set the rule. This and the ones after it that end in `by_group` say in `detail` by which rule,
    /// written as in the settings of the server, also if it was set in the browser.
    MemberJoinedByGroup,
    MemberRoleChanged,
    MemberRoleChangedByGroup,
    MemberRemoved,
    MemberRemovedByGroup,
    /// They have disconnected their account from the provider, and a rule had let them in.
    MemberDisconnected,
    /// The provider's list had made the account, nobody has used it, and its person has connected another one.
    MemberGivenUp,
    /// Their account was deleted.
    MemberDeleted,
    MemberLeft,
    /// An admin appointed an owner because no owner's account was enabled.
    OwnerRecovered,
    GroupCreated,
    GroupRenamed,
    GroupDeleted,
    GroupMemberAdded,
    GroupMemberAddedByGroup,
    GroupMemberRemoved,
    GroupMemberRemovedByGroup,
    GroupMemberDisconnected,
    InviteCreated,
    InviteLinkRenewed,
    InviteRevoked,
    /// Somebody invited a guest to a page. Neither the page nor the invite is said, here and in the two
    /// after it, because an admin may not know the page.
    PageInviteCreated,
    PageInviteLinkRenewed,
    PageInviteRevoked,
    TokenCreated,
    TokenRevoked,
    SpaceCreated,
    SpaceRenamed,
    SpaceDeleted,
    SpaceAccessChanged,
    /// Somebody who was a guest is a member again, and an admin had taken over their private space
    /// meanwhile. It is theirs alone now.
    PrivateSpaceReturned,
    /// Off every page that had it. The other changes of tags are not logged.
    TagDeleted,
    /// `subject` is the database that it was a column of, or the workspace.
    PropertyDeleted,
    /// The same, with `detail` as the name of the property, a colon and that of the option.
    OptionDeleted,
    /// With the model and where it is.
    AssistantSwitchedOn,
    AssistantSwitchedOff,
    /// An admin of the server took the model or the connection away from the workspace. With what it used.
    AssistantTakenAway,
    /// An admin of the server gave the connection another address. With the model and where it is now.
    AssistantMoved,
    /// Only of team spaces. What somebody does with their private one is their own business.
    SpaceOpenedToAssistant,
    SpaceClosedToAssistant,
    /// Somebody put the text of a page back as an older version has it. The page is named only to an admin who can
    /// open it, and to whoever did it.
    PageVersionRestored,
    /// An admin took over content that nobody had full access to.
    AccessTakenOver,
    /// Anybody who has the address can read a page from now on. This line and the five after it name the page
    /// to whoever can open it, and to whoever did it.
    PublicLinkCreated,
    PublicLinkChanged,
    /// Somebody else answers for it from now on. The detail is the id of that link, a space, and the name of whoever kept
    /// it until then.
    PublicLinkTaken,
    /// It has another address now, and the one before leads nowhere. The detail is the id of that link: a page
    /// has several.
    PublicLinkRenewed,
    /// Somebody with full access to the page had the server show the address of a link again. The detail is the
    /// id of that link, too.
    PublicLinkAddressShown,
    /// Somebody ended it, or it ended by itself. The detail says why.
    PublicLinkEnded,
    /// For the whole workspace.
    PublicLinksTurnedOn,
    PublicLinksTurnedOff,
    /// Somebody with full access to a page deleted a comment that another person wrote. This line and the one
    /// after it name the page to whoever can open it, and to whoever did it. Nothing else about comments is
    /// logged.
    CommentRemoved,
    /// Somebody with full access to a page deleted a whole thread of comments.
    ThreadRemoved,
}

words! {
    AuditAction {
        InstanceClaimed = "instance_claimed",
        WorkspaceCreated = "workspace_created",
        WorkspaceDeleted = "workspace_deleted",
        UserDisabled = "user_disabled",
        UserEnabled = "user_enabled",
        UserDeleted = "user_deleted",
        UserMadeAdmin = "user_made_admin",
        UserAdminRemoved = "user_admin_removed",
        ResetLinkCreated = "reset_link_created",
        PasswordReset = "password_reset",
        SsoAccountCreated = "sso_account_created",
        SsoConnected = "sso_connected",
        SsoDisconnected = "sso_disconnected",
        SsoAccountGivenUp = "sso_account_given_up",
        AiConnectionAdded = "ai_connection_added",
        AiConnectionChanged = "ai_connection_changed",
        AiConnectionKeyChanged = "ai_connection_key_changed",
        MeaningModelChosen = "meaning_model_chosen",
        MeaningModelBuiltIn = "meaning_model_built_in",
        AiConnectionDeleted = "ai_connection_deleted",
        SsoAdminGranted = "sso_admin_granted",
        SsoAdminRevoked = "sso_admin_revoked",
        SsoAccountDisabled = "sso_account_disabled",
        SsoAccountEnabled = "sso_account_enabled",
        SsoRuleAdded = "sso_rule_added",
        SsoRuleChanged = "sso_rule_changed",
        SsoRuleRemoved = "sso_rule_removed",
        SsoRuleApplied = "sso_rule_applied",
        ScimSecretMade = "scim_secret_made",
        ScimTurnedOff = "scim_turned_off",
        ScimHeldDecided = "scim_held_decided",
        WorkspaceRenamed = "workspace_renamed",
        MemberJoined = "member_joined",
        MemberJoinedByGroup = "member_joined_by_group",
        MemberRoleChanged = "member_role_changed",
        MemberRoleChangedByGroup = "member_role_changed_by_group",
        MemberRemoved = "member_removed",
        MemberRemovedByGroup = "member_removed_by_group",
        MemberDisconnected = "member_disconnected",
        MemberGivenUp = "member_given_up",
        MemberDeleted = "member_deleted",
        MemberLeft = "member_left",
        OwnerRecovered = "owner_recovered",
        GroupCreated = "group_created",
        GroupRenamed = "group_renamed",
        GroupDeleted = "group_deleted",
        GroupMemberAdded = "group_member_added",
        GroupMemberAddedByGroup = "group_member_added_by_group",
        GroupMemberRemoved = "group_member_removed",
        GroupMemberRemovedByGroup = "group_member_removed_by_group",
        GroupMemberDisconnected = "group_member_disconnected",
        InviteCreated = "invite_created",
        InviteLinkRenewed = "invite_link_renewed",
        InviteRevoked = "invite_revoked",
        PageInviteCreated = "page_invite_created",
        PageInviteLinkRenewed = "page_invite_link_renewed",
        PageInviteRevoked = "page_invite_revoked",
        TokenCreated = "token_created",
        TokenRevoked = "token_revoked",
        SpaceCreated = "space_created",
        SpaceRenamed = "space_renamed",
        SpaceDeleted = "space_deleted",
        SpaceAccessChanged = "space_access_changed",
        PrivateSpaceReturned = "private_space_returned",
        TagDeleted = "tag_deleted",
        PropertyDeleted = "property_deleted",
        OptionDeleted = "option_deleted",
        AssistantSwitchedOn = "assistant_switched_on",
        AssistantSwitchedOff = "assistant_switched_off",
        AssistantTakenAway = "assistant_taken_away",
        AssistantMoved = "assistant_moved",
        SpaceOpenedToAssistant = "space_opened_to_assistant",
        SpaceClosedToAssistant = "space_closed_to_assistant",
        PageVersionRestored = "page_version_restored",
        AccessTakenOver = "access_taken_over",
        PublicLinkCreated = "public_link_created",
        PublicLinkChanged = "public_link_changed",
        PublicLinkTaken = "public_link_taken",
        PublicLinkRenewed = "public_link_renewed",
        PublicLinkAddressShown = "public_link_address_shown",
        PublicLinkEnded = "public_link_ended",
        PublicLinksTurnedOn = "public_links_turned_on",
        PublicLinksTurnedOff = "public_links_turned_off",
        CommentRemoved = "comment_removed",
        ThreadRemoved = "thread_removed",
    }
}

/// Through what somebody did something. The name of an API token is the one it had then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuditVia {
    /// Without an API token: at a browser, or on the server itself.
    Session,
    /// By a program.
    Rest { token: TokenName },
    /// By an AI client.
    Mcp { token: TokenName },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AuditEntry {
    pub id: AuditEntryId,
    pub at: Timestamp,
    /// `null` for the command line and for what happened by itself.
    pub actor: Option<Person>,
    pub via: AuditVia,
    pub action: AuditAction,
    /// The id of what was changed: an account, a group, a space and so on, which is why it has no
    /// id type of its own. `null` for an invite to a page, and for a space, or a page with a public link, that
    /// the reader can neither open nor has changed themselves in this entry.
    pub subject: Option<String>,
    /// What `subject` is called now, if it is an account, also one that has left the workspace, a group,
    /// or a space or page that the reader can open. A deleted account is called `Deleted person`. `null` for everything else,
    /// and once a group, a space or a page is deleted.
    pub subject_name: Option<String>,
    /// Never holds a page title. `null` also for the name of a space whose `subject` is `null`.
    pub detail: Option<String>,
}

wire_list! {
    /// What was done, newest first.
    AuditPage of AuditEntry, after AuditEntryId, at most 100
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AuditPage::export_all(config)
}
